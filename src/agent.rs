use crate::api::AppState;
use crate::auth::{
    allows_agent_read, allows_agent_write, authenticate, AGENT_READ_REQUIRED, AGENT_WRITE_REQUIRED,
};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;

const AGENT_EVENT_CAPACITY: usize = 1000;
const MAX_AGENT_ID_BYTES: usize = 128;
const MAX_MESSAGE_BYTES: usize = 32 * 1024;
const MAX_OPERATION_BYTES: usize = 96 * 1024;
const MAX_OPERATION_OUTPUT_BYTES: usize = 24 * 1024;
const MAX_BATCH_BYTES: usize = 768 * 1024;
const DEFAULT_EVENT_LIMIT: usize = 100;
const MAX_EVENT_LIMIT: usize = 200;

#[derive(Debug, Clone, Serialize)]
pub struct AgentEvent {
    pub seq: u64,
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub role: String,
    pub content: String,
    pub created_at: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<Value>,
}

#[derive(Default)]
struct AgentInner {
    next_seq: u64,
    events: VecDeque<AgentEvent>,
    ids: HashMap<String, u64>,
}

pub struct AgentStore {
    inner: RwLock<AgentInner>,
}

pub struct AppendOutcome {
    pub event: AgentEvent,
    pub deduplicated: bool,
}

pub struct EventPage {
    pub cursor: u64,
    pub events: Vec<AgentEvent>,
    pub has_more: bool,
    pub reset: bool,
    pub oldest_cursor: u64,
    pub latest_cursor: u64,
}

impl AgentStore {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(AgentInner {
                next_seq: 1,
                events: VecDeque::new(),
                ids: HashMap::new(),
            }),
        }
    }

    pub async fn append(&self, mut event: AgentEvent) -> AppendOutcome {
        let mut inner = self.inner.write().await;
        if let Some(existing_seq) = inner.ids.get(&event.id).copied() {
            if let Some(existing) = inner.events.iter().find(|item| item.seq == existing_seq) {
                return AppendOutcome {
                    event: existing.clone(),
                    deduplicated: true,
                };
            }
        }

        event.seq = inner.next_seq;
        inner.next_seq = inner.next_seq.saturating_add(1);
        inner.ids.insert(event.id.clone(), event.seq);
        inner.events.push_back(event.clone());

        while inner.events.len() > AGENT_EVENT_CAPACITY {
            if let Some(oldest) = inner.events.pop_front() {
                inner.ids.remove(&oldest.id);
            }
        }

        AppendOutcome {
            event,
            deduplicated: false,
        }
    }

    pub async fn events_after(&self, after: u64, limit: usize) -> EventPage {
        let inner = self.inner.read().await;
        let oldest_cursor = inner.events.front().map(|event| event.seq).unwrap_or(0);
        let latest_cursor = inner.events.back().map(|event| event.seq).unwrap_or(0);
        let effective_after = after.min(latest_cursor);
        let reset = oldest_cursor > 0 && effective_after.saturating_add(1) < oldest_cursor;
        let start_after = if reset { 0 } else { effective_after };
        let max_events = limit.clamp(1, MAX_EVENT_LIMIT);

        let mut events = Vec::new();
        let mut batch_bytes = 0usize;
        let mut cursor = effective_after;

        for event in inner.events.iter().filter(|event| event.seq > start_after) {
            if events.len() >= max_events {
                break;
            }
            let event_bytes = serde_json::to_string(event)
                .map(|raw| raw.len())
                .unwrap_or(0);
            if !events.is_empty() && batch_bytes + event_bytes > MAX_BATCH_BYTES {
                break;
            }
            if events.is_empty() && event_bytes > MAX_BATCH_BYTES {
                break;
            }
            batch_bytes += event_bytes;
            cursor = event.seq;
            events.push(event.clone());
        }

        let has_more = inner.events.iter().any(|event| event.seq > cursor);
        EventPage {
            cursor,
            events,
            has_more,
            reset,
            oldest_cursor,
            latest_cursor,
        }
    }
}

#[derive(Deserialize)]
pub struct AgentMessageRequest {
    id: Option<String>,
    role: Option<String>,
    content: String,
    created_at: Option<String>,
}

#[derive(Deserialize)]
pub struct AgentEventRequest {
    id: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    role: Option<String>,
    content: Option<String>,
    created_at: Option<String>,
    status: Option<String>,
    operation: Option<Value>,
}

#[derive(Deserialize)]
pub struct AgentEventsQuery {
    after: Option<String>,
    limit: Option<usize>,
}

fn err_json(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "error": msg.into() })))
}

fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn valid_id(id: Option<String>, prefix: &str) -> Result<String, String> {
    let id = id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("{}-{}", prefix, uuid::Uuid::new_v4().simple()));
    if id.len() > MAX_AGENT_ID_BYTES {
        return Err(format!("Event id exceeds {} bytes", MAX_AGENT_ID_BYTES));
    }
    if !id
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | ':' | '.'))
    {
        return Err(
            "Event id may only contain ASCII letters, numbers, '-', '_', ':' and '.'".to_string(),
        );
    }
    Ok(id)
}

fn valid_optional_text(
    value: Option<String>,
    fallback: &str,
    max_bytes: usize,
    field: &str,
) -> Result<String, String> {
    let value = value.unwrap_or_else(|| fallback.to_string());
    if value.len() > max_bytes {
        return Err(format!("{} exceeds {} bytes", field, max_bytes));
    }
    Ok(value)
}

fn truncate_utf8(value: &str, max_bytes: usize) -> String {
    if value.len() <= max_bytes {
        return value.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… [truncated {} bytes]", &value[..end], value.len() - end)
}

const AGENT_STATUSES: &[&str] = &[
    "ok",
    "submitted",
    "running",
    "completed",
    "conflict",
    "failed",
    "cancelled",
    "timed_out",
];

fn valid_created_at(value: Option<String>) -> Result<String, String> {
    let Some(value) = value.filter(|value| !value.trim().is_empty()) else {
        return Ok(now_iso());
    };
    if value.len() > 64 || chrono::DateTime::parse_from_rfc3339(&value).is_err() {
        return Err("created_at must be a valid RFC3339/ISO-8601 timestamp".to_string());
    }
    Ok(value)
}

fn valid_status(value: Option<String>) -> Result<String, String> {
    let value = value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "ok".to_string());
    if value.len() > 64 || !AGENT_STATUSES.contains(&value.as_str()) {
        return Err(format!(
            "status must be one of: {}",
            AGENT_STATUSES.join(", ")
        ));
    }
    Ok(value)
}

fn bounded_operation(mut operation: Value) -> Result<Value, String> {
    if !operation.is_object() {
        return Err("operation must be an object".to_string());
    }
    for key in ["action", "target"] {
        if operation
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .is_none()
        {
            return Err(format!("operation.{} must be a non-empty string", key));
        }
    }

    if let Some(value) = operation.get("status") {
        let Some(status) = value.as_str() else {
            return Err("operation.status must be a string".to_string());
        };
        if !AGENT_STATUSES.contains(&status) {
            return Err(format!(
                "operation.status must be one of: {}",
                AGENT_STATUSES.join(", ")
            ));
        }
    }

    for key in ["output", "detail", "summary"] {
        if let Some(text) = operation
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
        {
            operation[key] = Value::String(truncate_utf8(&text, MAX_OPERATION_OUTPUT_BYTES));
        }
    }

    let size = serde_json::to_vec(&operation)
        .map_err(|error| error.to_string())?
        .len();
    if size > MAX_OPERATION_BYTES {
        return Err(format!("operation exceeds {} bytes", MAX_OPERATION_BYTES));
    }
    Ok(operation)
}

fn bounded_label(value: Option<String>, fallback: impl FnOnce() -> String) -> String {
    let value = value
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(fallback);
    truncate_utf8(&value, 128)
}

fn base_event(
    id: String,
    kind: &str,
    role: &str,
    content: String,
    created_at: Option<String>,
    status: Option<String>,
    operation: Option<Value>,
) -> AgentEvent {
    AgentEvent {
        seq: 0,
        id,
        kind: kind.to_string(),
        role: role.to_string(),
        content,
        created_at: bounded_label(created_at, now_iso),
        status: bounded_label(status, || "ok".to_string()),
        operation,
    }
}

fn message_event(req: AgentMessageRequest) -> Result<AgentEvent, String> {
    if req.role.as_deref().unwrap_or("user") != "user" {
        return Err("/api/agent/messages only accepts role=user messages".to_string());
    }
    let content = req.content.trim().to_string();
    if content.is_empty() {
        return Err("Message content must not be empty".to_string());
    }
    if content.len() > MAX_MESSAGE_BYTES {
        return Err(format!(
            "Message content exceeds {} bytes",
            MAX_MESSAGE_BYTES
        ));
    }
    let id = valid_id(req.id, "user-message")?;
    let created_at = valid_created_at(req.created_at)?;
    let event = base_event(
        id,
        "message",
        "user",
        content,
        Some(created_at),
        Some("submitted".to_string()),
        None,
    );
    Ok(event)
}

fn agent_event(req: AgentEventRequest) -> Result<AgentEvent, String> {
    let kind = req.kind.trim().to_string();
    let id = valid_id(req.id, "agent-event")?;
    match kind.as_str() {
        "message" => {
            if req.role.as_deref().unwrap_or("assistant") != "assistant" {
                return Err("Agent message events must use role=assistant".to_string());
            }
            let content =
                valid_optional_text(req.content, "", MAX_MESSAGE_BYTES, "Message content")?;
            if content.trim().is_empty() {
                return Err("Agent message content must not be empty".to_string());
            }
            let created_at = valid_created_at(req.created_at)?;
            let status = valid_status(req.status)?;
            Ok(base_event(
                id,
                "message",
                "assistant",
                content,
                Some(created_at),
                Some(status),
                None,
            ))
        }
        "operation" => {
            let operation = bounded_operation(
                req.operation
                    .ok_or_else(|| "operation events require an operation object".to_string())?,
            )?;
            let content = valid_optional_text(
                req.content,
                "Agent operation",
                MAX_MESSAGE_BYTES,
                "Operation content",
            )?;
            let created_at = valid_created_at(req.created_at)?;
            let status = valid_status(req.status)?;
            Ok(base_event(
                id,
                "operation",
                "assistant",
                content,
                Some(created_at),
                Some(status),
                Some(operation),
            ))
        }
        _ => Err("Event type must be 'message' or 'operation'".to_string()),
    }
}

fn accepted_response(outcome: AppendOutcome) -> (StatusCode, Json<Value>) {
    (
        StatusCode::ACCEPTED,
        Json(json!({
            "accepted": true,
            "deduplicated": outcome.deduplicated,
            "cursor": outcome.event.seq,
            "event": outcome.event,
        })),
    )
}

pub async fn post_agent_message(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<AgentMessageRequest>,
) -> impl IntoResponse {
    let started = Instant::now();
    let Some(token) = authenticate(&headers, &state.config.tokens) else {
        return err_json(StatusCode::UNAUTHORIZED, "Invalid or missing Bearer token");
    };
    if !allows_agent_write(token) {
        return err_json(StatusCode::FORBIDDEN, AGENT_WRITE_REQUIRED);
    }
    let event = match message_event(req) {
        Ok(event) => event,
        Err(message) => return err_json(StatusCode::BAD_REQUEST, message),
    };
    let outcome = state.agent.append(event).await;
    state.audit.record(
        &token.id,
        &token.name,
        "agent-message",
        &outcome.event.id,
        if outcome.deduplicated {
            "deduplicated"
        } else {
            "queued"
        },
        outcome.event.content.len(),
        started.elapsed().as_millis(),
    );
    accepted_response(outcome)
}

pub async fn post_agent_event(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<AgentEventRequest>,
) -> impl IntoResponse {
    let started = Instant::now();
    let Some(token) = authenticate(&headers, &state.config.tokens) else {
        return err_json(StatusCode::UNAUTHORIZED, "Invalid or missing Bearer token");
    };
    if !allows_agent_write(token) {
        return err_json(StatusCode::FORBIDDEN, AGENT_WRITE_REQUIRED);
    }
    let event = match agent_event(req) {
        Ok(event) => event,
        Err(message) => return err_json(StatusCode::BAD_REQUEST, message),
    };
    let outcome = state.agent.append(event).await;
    state.audit.record(
        &token.id,
        &token.name,
        "agent-event",
        &outcome.event.id,
        if outcome.deduplicated {
            "deduplicated"
        } else {
            "queued"
        },
        outcome.event.content.len(),
        started.elapsed().as_millis(),
    );
    accepted_response(outcome)
}

pub async fn get_agent_events(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(query): Query<AgentEventsQuery>,
) -> impl IntoResponse {
    let started = Instant::now();
    let Some(token) = authenticate(&headers, &state.config.tokens) else {
        return err_json(StatusCode::UNAUTHORIZED, "Invalid or missing Bearer token");
    };
    if !allows_agent_read(token) {
        return err_json(StatusCode::FORBIDDEN, AGENT_READ_REQUIRED);
    }
    let raw_after = query.after.as_deref().unwrap_or("0");
    let after = if raw_after == "latest" {
        u64::MAX
    } else {
        match raw_after.parse::<u64>() {
            Ok(value) => value,
            Err(_) => {
                return err_json(
                    StatusCode::BAD_REQUEST,
                    "Query parameter 'after' must be an unsigned integer cursor or 'latest'",
                )
            }
        }
    };
    let page = state
        .agent
        .events_after(after, query.limit.unwrap_or(DEFAULT_EVENT_LIMIT))
        .await;
    if !page.events.is_empty() || page.reset {
        state.audit.record(
            &token.id,
            &token.name,
            "agent-events",
            &format!("after={}", after),
            "ok",
            page.events.len(),
            started.elapsed().as_millis(),
        );
    }
    (
        StatusCode::OK,
        Json(json!({
            "cursor": page.cursor,
            "events": page.events,
            "has_more": page.has_more,
            "reset": page.reset,
            "oldest_cursor": page.oldest_cursor,
            "latest_cursor": page.latest_cursor,
            "max_batch_bytes": MAX_BATCH_BYTES,
        })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{RootConfig, TokenConfig};

    fn test_event(id: &str, content: &str) -> AgentEvent {
        AgentEvent {
            seq: 0,
            id: id.to_string(),
            kind: "message".to_string(),
            role: "assistant".to_string(),
            content: content.to_string(),
            created_at: now_iso(),
            status: "ok".to_string(),
            operation: None,
        }
    }

    #[tokio::test]
    async fn appends_and_reads_events_by_cursor() {
        let store = AgentStore::new();
        let first = store.append(test_event("one", "hello")).await.event;
        let second = store.append(test_event("two", "world")).await.event;
        assert_eq!(first.seq, 1);
        assert_eq!(second.seq, 2);

        let page = store.events_after(1, 100).await;
        assert_eq!(page.cursor, 2);
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].id, "two");
        assert!(!page.reset);
    }

    #[tokio::test]
    async fn duplicate_ids_are_deduplicated() {
        let store = AgentStore::new();
        assert!(!store.append(test_event("same", "first")).await.deduplicated);
        assert!(store.append(test_event("same", "retry")).await.deduplicated);
        let page = store.events_after(0, 100).await;
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].content, "first");
    }

    #[tokio::test]
    async fn future_cursor_is_clamped_to_latest_without_replay() {
        let store = AgentStore::new();
        store.append(test_event("one", "hello")).await;
        store.append(test_event("two", "world")).await;

        let page = store.events_after(u64::MAX, 100).await;
        assert_eq!(page.cursor, 2);
        assert!(page.events.is_empty());
        assert!(!page.reset);
        assert!(!page.has_more);
    }

    #[tokio::test]
    async fn eviction_marks_reset_and_returns_retained_events() {
        let store = AgentStore::new();
        for index in 0..(AGENT_EVENT_CAPACITY + 2) {
            store
                .append(test_event(&format!("event-{}", index), "x"))
                .await;
        }
        let page = store.events_after(0, 1).await;
        assert!(page.reset);
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.oldest_cursor, 3);
        assert_eq!(page.cursor, 3);
    }

    #[tokio::test]
    async fn event_limit_and_batch_bytes_bound_pages() {
        let store = AgentStore::new();
        for index in 0..5 {
            store
                .append(test_event(&format!("event-{}", index), &"x".repeat(1024)))
                .await;
        }
        let page = store.events_after(0, 2).await;
        assert_eq!(page.events.len(), 2);
        assert_eq!(page.cursor, 2);
        assert!(page.has_more);
    }

    #[test]
    fn large_operation_output_is_truncated() {
        let operation = json!({
            "action": "exec",
            "target": "cargo test",
            "status": "completed",
            "output": "x".repeat(MAX_OPERATION_OUTPUT_BYTES + 100)
        });
        let bounded = bounded_operation(operation).unwrap();
        let output = bounded["output"].as_str().unwrap();
        assert!(output.contains("truncated"));
        assert!(serde_json::to_vec(&bounded).unwrap().len() <= MAX_OPERATION_BYTES);
    }

    #[test]
    fn validates_event_shapes() {
        assert!(agent_event(AgentEventRequest {
            id: Some("assistant-1".into()),
            kind: "message".into(),
            role: Some("assistant".into()),
            content: Some("done".into()),
            created_at: None,
            status: None,
            operation: None,
        })
        .is_ok());

        assert!(agent_event(AgentEventRequest {
            id: None,
            kind: "operation".into(),
            role: None,
            content: None,
            created_at: None,
            status: None,
            operation: None,
        })
        .is_err());

        assert!(agent_event(AgentEventRequest {
            id: None,
            kind: "operation".into(),
            role: None,
            content: None,
            created_at: None,
            status: None,
            operation: Some(json!({})),
        })
        .is_err());

        assert!(agent_event(AgentEventRequest {
            id: None,
            kind: "message".into(),
            role: Some("assistant".into()),
            content: Some("done".into()),
            created_at: Some("not-a-date".into()),
            status: None,
            operation: None,
        })
        .is_err());

        assert!(agent_event(AgentEventRequest {
            id: None,
            kind: "message".into(),
            role: Some("assistant".into()),
            content: Some("done".into()),
            created_at: None,
            status: Some("definitely-not-a-status".into()),
            operation: None,
        })
        .is_err());
    }

    #[tokio::test]
    async fn http_agent_bridge_roundtrip() {
        use crate::api::build_router;
        use crate::audit::AuditLogger;
        use crate::config::{AppConfig, RootConfig, TokenConfig};
        use crate::exec::ExecManager;
        use crate::tunnel::TunnelState;
        use axum::body::{to_bytes, Body};
        use axum::http::Request;
        use tower::ServiceExt;

        let secret = "test-secret-with-enough-length";
        let audit_path = std::env::temp_dir().join(format!(
            "geminilink-agent-test-{}.jsonl",
            uuid::Uuid::new_v4().simple()
        ));
        let state = Arc::new(AppState {
            config: AppConfig {
                device_name: "test-device".into(),
                bind_addr: "127.0.0.1:0".into(),
                audit_log_path: audit_path.clone(),
                max_read_bytes: 1024,
                max_write_bytes: 1024,
                tunnel: Default::default(),
                tokens: vec![TokenConfig {
                    id: "test-token".into(),
                    name: "Test Token".into(),
                    secret: secret.into(),
                    scopes: vec![],
                    roots: vec![RootConfig {
                        alias: "workspace".into(),
                        path: std::env::temp_dir(),
                        read_only: false,
                    }],
                    allow_exec: false,
                    exec_timeout_secs: 1,
                    exec_allowlist: vec![],
                }],
                blocked_patterns: vec![],
            },
            audit: AuditLogger::new(audit_path),
            exec: ExecManager::new(),
            agent: AgentStore::new(),
            tunnel: Arc::new(RwLock::new(TunnelState {
                mode: "none".into(),
                public_url: None,
                status: "disabled".into(),
            })),
        });
        let app = build_router(state);

        let unauthorized = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/agent/events?after=0")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

        let post_message = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/agent/messages")
                    .header("authorization", format!("Bearer {}", secret))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"id":"user-http-1","role":"user","content":"hello agent"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(post_message.status(), StatusCode::ACCEPTED);

        let post_reply = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/agent/events")
                    .header("authorization", format!("Bearer {}", secret))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"id":"assistant-http-1","type":"message","role":"assistant","content":"hello user"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(post_reply.status(), StatusCode::ACCEPTED);

        let events_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/agent/events?after=0&limit=10")
                    .header("authorization", format!("Bearer {}", secret))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(events_response.status(), StatusCode::OK);
        let body = to_bytes(events_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let payload: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(payload["cursor"], 2);
        assert_eq!(payload["events"].as_array().unwrap().len(), 2);
        assert_eq!(payload["events"][0]["id"], "user-http-1");
        assert_eq!(payload["events"][1]["id"], "assistant-http-1");

        let latest_response = app
            .oneshot(
                Request::builder()
                    .uri("/api/agent/events?after=latest&limit=1")
                    .header("authorization", format!("Bearer {}", secret))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(latest_response.status(), StatusCode::OK);
        let body = to_bytes(latest_response.into_body(), usize::MAX)
            .await
            .unwrap();
        let payload: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(payload["cursor"], 2);
        assert!(payload["events"].as_array().unwrap().is_empty());
    }

    fn scoped_token(id: &str, secret: &str, scopes: &[&str]) -> TokenConfig {
        TokenConfig {
            id: id.into(),
            name: id.into(),
            secret: secret.into(),
            scopes: scopes.iter().map(|scope| (*scope).to_string()).collect(),
            roots: vec![RootConfig {
                alias: "workspace".into(),
                path: std::env::temp_dir(),
                read_only: true,
            }],
            allow_exec: false,
            exec_timeout_secs: 1,
            exec_allowlist: vec![],
        }
    }

    fn test_app(tokens: Vec<TokenConfig>) -> axum::Router {
        use crate::api::build_router;
        use crate::audit::AuditLogger;
        use crate::config::AppConfig;
        use crate::exec::ExecManager;
        use crate::tunnel::TunnelState;

        let audit_path = std::env::temp_dir().join(format!(
            "geminilink-agent-scope-test-{}.jsonl",
            uuid::Uuid::new_v4().simple()
        ));
        let state = Arc::new(AppState {
            config: AppConfig {
                device_name: "test-device".into(),
                bind_addr: "127.0.0.1:0".into(),
                audit_log_path: audit_path.clone(),
                max_read_bytes: 1024,
                max_write_bytes: 1024,
                tunnel: Default::default(),
                tokens,
                blocked_patterns: vec![],
            },
            audit: AuditLogger::new(audit_path),
            exec: ExecManager::new(),
            agent: AgentStore::new(),
            tunnel: Arc::new(RwLock::new(TunnelState {
                mode: "none".into(),
                public_url: None,
                status: "disabled".into(),
            })),
        });
        build_router(state)
    }

    async fn send(
        app: axum::Router,
        method: &str,
        uri: &str,
        secret: &str,
        body: Option<&str>,
    ) -> (StatusCode, Value) {
        use axum::body::{to_bytes, Body};
        use axum::http::Request;
        use tower::ServiceExt;

        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {}", secret));
        if body.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        let response = app
            .oneshot(
                builder
                    .body(Body::from(body.unwrap_or("").to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let payload = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, payload)
    }

    #[tokio::test]
    async fn read_only_token_cannot_write_agent_events() {
        use crate::auth::{SCOPE_AGENT_READ, SCOPE_AGENT_WRITE};

        let read_secret = "read-only-agent-token-secret";
        let legacy_secret = "legacy-read-write-token-secret";
        let writer_secret = "explicit-writer-token-secret";
        let app = test_app(vec![
            scoped_token("observer", read_secret, &[SCOPE_AGENT_READ]),
            scoped_token("legacy", legacy_secret, &[]),
            scoped_token(
                "writer",
                writer_secret,
                &[SCOPE_AGENT_READ, SCOPE_AGENT_WRITE],
            ),
        ]);

        let (status, payload) = send(
            app.clone(),
            "POST",
            "/api/agent/messages",
            read_secret,
            Some(r#"{"id":"user-ro","role":"user","content":"should be rejected"}"#),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(payload["error"].as_str().unwrap().contains("agent:write"));

        let (status, payload) = send(
            app.clone(),
            "POST",
            "/api/agent/events",
            read_secret,
            Some(
                r#"{"id":"op-ro","type":"operation","role":"assistant","content":"injected","operation":{"action":"exec","target":"cargo test","status":"running"}}"#,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(payload["error"].as_str().unwrap().contains("agent:write"));

        let (status, payload) = send(
            app.clone(),
            "GET",
            "/api/agent/events?after=0",
            read_secret,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(payload["events"].as_array().unwrap().is_empty());

        let (status, _) = send(
            app.clone(),
            "POST",
            "/api/agent/messages",
            legacy_secret,
            Some(r#"{"id":"user-legacy","role":"user","content":"from legacy token"}"#),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);

        let (status, payload) = send(
            app.clone(),
            "GET",
            "/api/agent/events?after=0",
            read_secret,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(payload["events"].as_array().unwrap().len(), 1);
        assert_eq!(payload["events"][0]["id"], "user-legacy");

        let (status, _) = send(
            app.clone(),
            "POST",
            "/api/agent/events",
            writer_secret,
            Some(r#"{"id":"assistant-writer","type":"message","role":"assistant","content":"from writer"}"#),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);

        let (status, payload) = send(
            app.clone(),
            "GET",
            "/api/agent/events?after=0",
            read_secret,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let events = payload["events"].as_array().unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[1]["id"], "assistant-writer");

        let (status, payload) = send(app, "GET", "/_ui/status", read_secret, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(payload["tokens"][0]["scopes"][0], "agent:read");
        assert!(payload["tokens"][1]["scopes"]
            .as_array()
            .unwrap()
            .is_empty());
    }
}

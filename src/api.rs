use crate::agent::{get_agent_events, post_agent_event, post_agent_message, AgentStore};
use crate::audit::AuditLogger;
use crate::auth::authenticate;
use crate::config::AppConfig;
use crate::exec::ExecManager;
use crate::path_guard::{is_blocked_path, resolve_path};
use crate::tunnel::TunnelState;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};
use tokio::sync::RwLock;
use walkdir::WalkDir;

const DASHBOARD_HTML: &str = include_str!("../ui/index.html");

pub struct AppState {
    pub config: AppConfig,
    pub audit: AuditLogger,
    pub exec: ExecManager,
    pub agent: AgentStore,
    pub tunnel: Arc<RwLock<TunnelState>>,
}

pub fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        // Local-only dashboard (blocked if forwarded through tunnel)
        .route("/_ui", get(local_ui))
        .route("/_ui/status", get(local_ui_status))
        // Agent REST API
        .route("/health", get(health))
        .route("/roots", get(get_roots))
        .route("/list", get(list_dir))
        .route("/read", get(read_file))
        .route("/write", post(write_file))
        .route("/patch", post(patch_file))
        .route("/mkdir", post(make_dir))
        .route("/search", post(search_files))
        .route("/exec", post(exec_submit))
        .route("/exec/:job_id", get(exec_status))
        .route("/exec/:job_id/cancel", post(exec_cancel))
        // polling-v1 agent bridge: local clients post user messages here;
        // remote agents consume the shared event stream and append assistant/operation events.
        .route("/api/agent/messages", post(post_agent_message))
        .route("/api/agent/events", get(get_agent_events).post(post_agent_event))
        .with_state(state)
}

fn is_forwarded_request(headers: &HeaderMap) -> bool {
    headers.contains_key("cf-connecting-ip")
        || headers.contains_key("cf-ray")
        || headers.contains_key("x-forwarded-for")
}

async fn local_ui(headers: HeaderMap) -> impl IntoResponse {
    if is_forwarded_request(&headers) {
        return (
            StatusCode::FORBIDDEN,
            Html("<h1>403 Forbidden</h1><p>Dashboard is localhost-only.</p>"),
        );
    }
    (StatusCode::OK, Html(DASHBOARD_HTML))
}

async fn local_ui_status(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if is_forwarded_request(&headers) {
        return err_json(StatusCode::FORBIDDEN, "Dashboard API is localhost-only");
    }
    let tunnel = state.tunnel.read().await.clone();
    let tokens_summary: Vec<Value> = state
        .config
        .tokens
        .iter()
        .map(|t| {
            json!({
                "id": t.id,
                "name": t.name,
                "secret": t.secret,
                "scopes": t.scopes,
                "allow_exec": t.allow_exec,
                "roots": t.roots.iter().map(|r| json!({
                    "alias": r.alias,
                    "path": r.path.display().to_string(),
                    "read_only": r.read_only
                })).collect::<Vec<_>>()
            })
        })
        .collect();

    (
        StatusCode::OK,
        Json(json!({
            "device_name": state.config.device_name,
            "bind_addr": state.config.bind_addr,
            "tunnel": {
                "mode": tunnel.mode,
                "status": tunnel.status,
                "public_url": tunnel.public_url
            },
            "tokens": tokens_summary,
            "recent_audit": state.audit.recent_entries()
        })),
    )
}

fn err_json(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "error": msg.into() })))
}

fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn mtime_ms(path: &PathBuf) -> u128 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// Write file atomically via a sibling temp file + rename so Antigravity never reads partial writes.
fn atomic_write(target: &PathBuf, bytes: &[u8]) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| "Target file has no parent directory".to_string())?;
    fs::create_dir_all(parent).map_err(|e| format!("Failed to create parent directory: {}", e))?;

    let tmp_name = format!(
        ".{}.geminilink.tmp.{}",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file"),
        uuid::Uuid::new_v4().simple()
    );
    let tmp_path = parent.join(tmp_name);

    {
        let mut f = fs::File::create(&tmp_path)
            .map_err(|e| format!("Failed to create temp file: {}", e))?;
        f.write_all(bytes)
            .map_err(|e| format!("Failed to write temp file: {}", e))?;
        let _ = f.sync_all();
    }

    // On Windows, fs::rename fails if destination exists; remove or replace cleanly.
    #[cfg(windows)]
    {
        if target.exists() {
            let _ = fs::remove_file(target);
        }
    }

    fs::rename(&tmp_path, target).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed to finalize atomic write: {}", e)
    })
}

async fn health(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "status": "ok",
            "service": "geminilink",
            "version": env!("CARGO_PKG_VERSION"),
            "device_name": state.config.device_name
        })),
    )
}

async fn get_roots(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let started = Instant::now();
    let Some(token) = authenticate(&headers, &state.config.tokens) else {
        return err_json(StatusCode::UNAUTHORIZED, "Invalid or missing Bearer token");
    };
    let roots: Vec<Value> = token
        .roots
        .iter()
        .map(|r| {
            json!({
                "alias": r.alias,
                "path": r.path.display().to_string(),
                "read_only": r.read_only,
                "exists": r.path.exists()
            })
        })
        .collect();
    state.audit.record(
        &token.id,
        &token.name,
        "roots",
        "*",
        "ok",
        0,
        started.elapsed().as_millis(),
    );
    (
        StatusCode::OK,
        Json(json!({
            "device_name": state.config.device_name,
            "token_name": token.name,
            "allow_exec": token.allow_exec,
            "roots": roots
        })),
    )
}

#[derive(Deserialize)]
struct PathQuery {
    root: Option<String>,
    #[serde(default)]
    path: String,
}

#[derive(Serialize)]
struct DirEntryInfo {
    name: String,
    path: String,
    is_dir: bool,
    size: u64,
    mtime_ms: u128,
}

async fn list_dir(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<PathQuery>,
) -> impl IntoResponse {
    let started = Instant::now();
    let Some(token) = authenticate(&headers, &state.config.tokens) else {
        return err_json(StatusCode::UNAUTHORIZED, "Invalid or missing Bearer token");
    };
    let resolved = match resolve_path(
        token,
        q.root.as_deref(),
        &q.path,
        &state.config.blocked_patterns,
        true,
        false,
    ) {
        Ok(r) => r,
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e),
    };
    if !resolved.target_path.is_dir() {
        return err_json(StatusCode::BAD_REQUEST, "Target path is not a directory");
    }
    let read_dir = match fs::read_dir(&resolved.target_path) {
        Ok(rd) => rd,
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, format!("read_dir failed: {}", e)),
    };

    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let p = item.path();
        let rel = p
            .strip_prefix(&resolved.root_canonical)
            .ok()
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if is_blocked_path(&rel, &state.config.blocked_patterns) {
            continue;
        }
        let meta = item.metadata().ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let mtime = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis())
            .unwrap_or(0);
        entries.push(DirEntryInfo {
            name: item.file_name().to_string_lossy().to_string(),
            path: rel,
            is_dir,
            size,
            mtime_ms: mtime,
        });
    }
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
    state.audit.record(
        &token.id,
        &token.name,
        "list",
        &format!("{}:{}", resolved.root_alias, resolved.relative_path),
        "ok",
        entries.len(),
        started.elapsed().as_millis(),
    );
    (
        StatusCode::OK,
        Json(json!({
            "root": resolved.root_alias,
            "path": resolved.relative_path,
            "entries": entries
        })),
    )
}

async fn read_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<PathQuery>,
) -> impl IntoResponse {
    let started = Instant::now();
    let Some(token) = authenticate(&headers, &state.config.tokens) else {
        return err_json(StatusCode::UNAUTHORIZED, "Invalid or missing Bearer token");
    };
    let resolved = match resolve_path(
        token,
        q.root.as_deref(),
        &q.path,
        &state.config.blocked_patterns,
        true,
        false,
    ) {
        Ok(r) => r,
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e),
    };
    if !resolved.target_path.is_file() {
        return err_json(StatusCode::BAD_REQUEST, "Target path is not a file");
    }
    let bytes = match fs::read(&resolved.target_path) {
        Ok(b) => b,
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to read file: {}", e)),
    };
    if bytes.len() > state.config.max_read_bytes {
        return err_json(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("File exceeds max_read_bytes ({})", state.config.max_read_bytes),
        );
    }
    let hash = sha256_hex(&bytes);
    let content = String::from_utf8_lossy(&bytes).to_string();
    state.audit.record(
        &token.id,
        &token.name,
        "read",
        &format!("{}:{}", resolved.root_alias, resolved.relative_path),
        "ok",
        bytes.len(),
        started.elapsed().as_millis(),
    );
    (
        StatusCode::OK,
        Json(json!({
            "root": resolved.root_alias,
            "path": resolved.relative_path,
            "size": bytes.len(),
            "sha256": hash,
            "mtime_ms": mtime_ms(&resolved.target_path),
            "content": content
        })),
    )
}

#[derive(Deserialize)]
struct WriteRequest {
    root: Option<String>,
    path: String,
    content: String,
    /// Optional SHA-256 optimistic concurrency guard (recommended when dual-wielding with Antigravity).
    expected_sha256: Option<String>,
}

async fn write_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<WriteRequest>,
) -> impl IntoResponse {
    let started = Instant::now();
    let Some(token) = authenticate(&headers, &state.config.tokens) else {
        return err_json(StatusCode::UNAUTHORIZED, "Invalid or missing Bearer token");
    };
    let resolved = match resolve_path(
        token,
        req.root.as_deref(),
        &req.path,
        &state.config.blocked_patterns,
        false,
        true,
    ) {
        Ok(r) => r,
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e),
    };
    let bytes = req.content.as_bytes();
    if bytes.len() > state.config.max_write_bytes {
        return err_json(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("Content exceeds max_write_bytes ({})", state.config.max_write_bytes),
        );
    }

    // Optimistic concurrency lock check
    if let Some(expected) = &req.expected_sha256 {
        if resolved.target_path.exists() {
            let current_bytes = match fs::read(&resolved.target_path) {
                Ok(b) => b,
                Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, format!("Read check failed: {}", e)),
            };
            let current_hash = sha256_hex(&current_bytes);
            if !current_hash.eq_ignore_ascii_case(expected.trim()) {
                state.audit.record(
                    &token.id,
                    &token.name,
                    "write",
                    &format!("{}:{}", resolved.root_alias, resolved.relative_path),
                    "conflict",
                    bytes.len(),
                    started.elapsed().as_millis(),
                );
                return (
                    StatusCode::CONFLICT,
                    Json(json!({
                        "error": "Conflict: file was modified externally (e.g. by Antigravity). Re-read before writing.",
                        "expected_sha256": expected,
                        "current_sha256": current_hash,
                        "mtime_ms": mtime_ms(&resolved.target_path)
                    })),
                );
            }
        }
    }

    if let Err(e) = atomic_write(&resolved.target_path, bytes) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    let new_hash = sha256_hex(bytes);
    state.audit.record(
        &token.id,
        &token.name,
        "write",
        &format!("{}:{}", resolved.root_alias, resolved.relative_path),
        "ok",
        bytes.len(),
        started.elapsed().as_millis(),
    );
    (
        StatusCode::OK,
        Json(json!({
            "root": resolved.root_alias,
            "path": resolved.relative_path,
            "bytes_written": bytes.len(),
            "sha256": new_hash,
            "mtime_ms": mtime_ms(&resolved.target_path)
        })),
    )
}

#[derive(Deserialize)]
struct PatchRequest {
    root: Option<String>,
    path: String,
    find: String,
    replace: String,
    expected_sha256: Option<String>,
    #[serde(default)]
    replace_all: bool,
}

async fn patch_file(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<PatchRequest>,
) -> impl IntoResponse {
    let started = Instant::now();
    let Some(token) = authenticate(&headers, &state.config.tokens) else {
        return err_json(StatusCode::UNAUTHORIZED, "Invalid or missing Bearer token");
    };
    let resolved = match resolve_path(
        token,
        req.root.as_deref(),
        &req.path,
        &state.config.blocked_patterns,
        true,
        true,
    ) {
        Ok(r) => r,
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e),
    };
    let current_bytes = match fs::read(&resolved.target_path) {
        Ok(b) => b,
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to read file: {}", e)),
    };
    let current_hash = sha256_hex(&current_bytes);
    if let Some(expected) = &req.expected_sha256 {
        if !current_hash.eq_ignore_ascii_case(expected.trim()) {
            return (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": "Conflict: file changed since last read. Re-read before patching.",
                    "expected_sha256": expected,
                    "current_sha256": current_hash
                })),
            );
        }
    }

    let text = String::from_utf8_lossy(&current_bytes).to_string();
    let count = text.matches(&req.find).count();
    if count == 0 {
        return err_json(StatusCode::BAD_REQUEST, "Target 'find' snippet not found in file");
    }
    if count > 1 && !req.replace_all {
        return err_json(
            StatusCode::BAD_REQUEST,
            format!("Target 'find' snippet matched {} times; provide more context or set replace_all=true", count),
        );
    }

    let updated = if req.replace_all {
        text.replace(&req.find, &req.replace)
    } else {
        text.replacen(&req.find, &req.replace, 1)
    };
    let out_bytes = updated.as_bytes();
    if out_bytes.len() > state.config.max_write_bytes {
        return err_json(StatusCode::PAYLOAD_TOO_LARGE, "Patched file exceeds max_write_bytes");
    }
    if let Err(e) = atomic_write(&resolved.target_path, out_bytes) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    let new_hash = sha256_hex(out_bytes);
    state.audit.record(
        &token.id,
        &token.name,
        "patch",
        &format!("{}:{}", resolved.root_alias, resolved.relative_path),
        "ok",
        out_bytes.len(),
        started.elapsed().as_millis(),
    );
    (
        StatusCode::OK,
        Json(json!({
            "root": resolved.root_alias,
            "path": resolved.relative_path,
            "replacements": if req.replace_all { count } else { 1 },
            "sha256": new_hash
        })),
    )
}

#[derive(Deserialize)]
struct MkdirRequest {
    root: Option<String>,
    path: String,
}

async fn make_dir(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<MkdirRequest>,
) -> impl IntoResponse {
    let started = Instant::now();
    let Some(token) = authenticate(&headers, &state.config.tokens) else {
        return err_json(StatusCode::UNAUTHORIZED, "Invalid or missing Bearer token");
    };
    let resolved = match resolve_path(
        token,
        req.root.as_deref(),
        &req.path,
        &state.config.blocked_patterns,
        false,
        true,
    ) {
        Ok(r) => r,
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e),
    };
    if let Err(e) = fs::create_dir_all(&resolved.target_path) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, format!("mkdir failed: {}", e));
    }
    state.audit.record(
        &token.id,
        &token.name,
        "mkdir",
        &format!("{}:{}", resolved.root_alias, resolved.relative_path),
        "ok",
        0,
        started.elapsed().as_millis(),
    );
    (
        StatusCode::OK,
        Json(json!({
            "root": resolved.root_alias,
            "path": resolved.relative_path,
            "created": true
        })),
    )
}

#[derive(Deserialize)]
struct SearchRequest {
    root: Option<String>,
    #[serde(default)]
    path: String,
    query: String,
    #[serde(default)]
    content_search: bool,
    #[serde(default = "default_search_limit")]
    limit: usize,
}

fn default_search_limit() -> usize {
    50
}

async fn search_files(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<SearchRequest>,
) -> impl IntoResponse {
    let started = Instant::now();
    let Some(token) = authenticate(&headers, &state.config.tokens) else {
        return err_json(StatusCode::UNAUTHORIZED, "Invalid or missing Bearer token");
    };
    let resolved = match resolve_path(
        token,
        req.root.as_deref(),
        &req.path,
        &state.config.blocked_patterns,
        true,
        false,
    ) {
        Ok(r) => r,
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e),
    };

    let q_lower = req.query.to_lowercase();
    let max_results = req.limit.min(200);
    let mut matches = Vec::new();
    let skip_dirs = [".git", "node_modules", "target", "dist", "build", ".venv", "__pycache__"];

    for entry in WalkDir::new(&resolved.target_path)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !(e.file_type().is_dir() && skip_dirs.iter().any(|s| *s == name))
        })
        .flatten()
    {
        if matches.len() >= max_results {
            break;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(&resolved.root_canonical)
            .ok()
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        if is_blocked_path(&rel, &state.config.blocked_patterns) {
            continue;
        }

        if !req.content_search {
            if rel.to_lowercase().contains(&q_lower) {
                matches.push(json!({ "path": rel }));
            }
        } else {
            let meta_len = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if meta_len > 512 * 1024 {
                continue;
            }
            if let Ok(bytes) = fs::read(entry.path()) {
                if let Ok(text) = String::from_utf8(bytes) {
                    for (idx, line) in text.lines().enumerate() {
                        if line.to_lowercase().contains(&q_lower) {
                            matches.push(json!({
                                "path": rel,
                                "line": idx + 1,
                                "preview": line.chars().take(180).collect::<String>()
                            }));
                            break;
                        }
                    }
                }
            }
        }
    }

    state.audit.record(
        &token.id,
        &token.name,
        "search",
        &format!("{}:{}", resolved.root_alias, req.query),
        "ok",
        matches.len(),
        started.elapsed().as_millis(),
    );

    (
        StatusCode::OK,
        Json(json!({
            "root": resolved.root_alias,
            "query": req.query,
            "count": matches.len(),
            "matches": matches
        })),
    )
}

#[derive(Deserialize)]
struct ExecRequest {
    root: Option<String>,
    #[serde(default)]
    cwd: String,
    command: String,
}

async fn exec_submit(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<ExecRequest>,
) -> impl IntoResponse {
    let started = Instant::now();
    let Some(token) = authenticate(&headers, &state.config.tokens) else {
        return err_json(StatusCode::UNAUTHORIZED, "Invalid or missing Bearer token");
    };
    if !token.allow_exec {
        return err_json(
            StatusCode::FORBIDDEN,
            "Command execution is disabled for this token (set allow_exec: true in geminilink.json)",
        );
    }
    if !ExecManager::is_command_allowed(&req.command, &token.exec_allowlist) {
        return err_json(
            StatusCode::FORBIDDEN,
            format!("Command '{}' is not permitted by exec_allowlist", req.command),
        );
    }
    let resolved = match resolve_path(
        token,
        req.root.as_deref(),
        &req.cwd,
        &state.config.blocked_patterns,
        true,
        false,
    ) {
        Ok(r) => r,
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e),
    };
    let job = state
        .exec
        .submit(req.command.clone(), resolved.target_path, token.exec_timeout_secs)
        .await;
    state.audit.record(
        &token.id,
        &token.name,
        "exec",
        &req.command,
        "submitted",
        0,
        started.elapsed().as_millis(),
    );
    (StatusCode::ACCEPTED, Json(json!(job)))
}

async fn exec_status(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(job_id): Path<String>,
) -> impl IntoResponse {
    if authenticate(&headers, &state.config.tokens).is_none() {
        return err_json(StatusCode::UNAUTHORIZED, "Invalid or missing Bearer token");
    }
    match state.exec.get(&job_id).await {
        Some(job) => (StatusCode::OK, Json(json!(job))),
        None => err_json(StatusCode::NOT_FOUND, "Exec job not found"),
    }
}

async fn exec_cancel(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(job_id): Path<String>,
) -> impl IntoResponse {
    if authenticate(&headers, &state.config.tokens).is_none() {
        return err_json(StatusCode::UNAUTHORIZED, "Invalid or missing Bearer token");
    }
    let cancelled = state.exec.cancel(&job_id).await;
    (
        StatusCode::OK,
        Json(json!({ "job_id": job_id, "cancelled": cancelled })),
    )
}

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
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime};
use tokio::sync::RwLock;

/// Newest events kept in memory and in the JSONL log.
///
/// Poll responses stay paged separately by `MAX_EVENT_LIMIT` and `MAX_BATCH_BYTES`.
const AGENT_EVENT_CAPACITY: usize = 1000;
const MAX_AGENT_ID_BYTES: usize = 128;
const MAX_MESSAGE_BYTES: usize = 32 * 1024;
const MAX_OPERATION_BYTES: usize = 96 * 1024;
const MAX_OPERATION_OUTPUT_BYTES: usize = 24 * 1024;
const MAX_BATCH_BYTES: usize = 768 * 1024;
const DEFAULT_EVENT_LIMIT: usize = 100;
const MAX_EVENT_LIMIT: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentEvent {
    pub seq: u64,
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub role: String,
    pub content: String,
    pub created_at: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<Value>,
}

#[derive(Debug)]
struct AgentInner {
    next_seq: u64,
    events: VecDeque<AgentEvent>,
    ids: HashMap<String, u64>,
}

impl AgentInner {
    fn empty() -> Self {
        Self {
            next_seq: 1,
            events: VecDeque::new(),
            ids: HashMap::new(),
        }
    }
}

/// Shared agent event bus.
///
/// `open` mirrors the retained window to a JSONL file (one event per line, same
/// style as the audit log) plus a cursor marker. Restarting loads that window
/// and continues sequence numbers from the marker so cursors stay monotonic.
/// If the log exists but cannot be read, `open` fails instead of starting empty.
#[derive(Debug)]
pub struct AgentStore {
    path: Option<PathBuf>,
    inner: RwLock<AgentInner>,
}

#[derive(Debug)]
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
    /// Ephemeral bus. Tests that do not cover restart use this.
    pub fn new() -> Self {
        Self {
            path: None,
            inner: RwLock::new(AgentInner::empty()),
        }
    }

    /// Load the retained JSONL window at `path` and append future events there.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        let inner = load_persisted(&path)?;
        tracing::info!(
            "agent event log {} restored {} events; next cursor is {}",
            path.display(),
            inner.events.len(),
            inner.next_seq
        );
        Ok(Self {
            path: Some(path),
            inner: RwLock::new(inner),
        })
    }

    pub async fn append(&self, mut event: AgentEvent) -> Result<AppendOutcome, String> {
        let mut inner = self.inner.write().await;
        if let Some(existing_seq) = inner.ids.get(&event.id).copied() {
            if let Some(existing) = inner.events.iter().find(|item| item.seq == existing_seq) {
                return Ok(AppendOutcome {
                    event: existing.clone(),
                    deduplicated: true,
                });
            }
        }

        event.seq = inner.next_seq;
        let next_seq = inner.next_seq.saturating_add(1);
        let mut events = inner.events.clone();
        let mut ids = inner.ids.clone();
        ids.insert(event.id.clone(), event.seq);
        events.push_back(event.clone());
        while events.len() > AGENT_EVENT_CAPACITY {
            if let Some(oldest) = events.pop_front() {
                ids.remove(&oldest.id);
            }
        }

        if let Some(path) = self.path.clone() {
            let persisted = events.clone();
            // The write lock stays held so a later append cannot publish a stale snapshot.
            // spawn_blocking keeps the fsync off the tokio worker.
            let write_result = tokio::task::spawn_blocking(move || {
                write_events_atomic(&path, next_seq, &persisted)
            })
            .await
            .map_err(|err| format!("Agent event log write task failed: {err}"))?;
            if let Err(err) = write_result {
                return Err(err);
            }
        }

        inner.next_seq = next_seq;
        inner.events = events;
        inner.ids = ids;
        Ok(AppendOutcome {
            event,
            deduplicated: false,
        })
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

#[derive(Debug, Deserialize)]
struct CursorMarker {
    record: String,
    next_seq: u64,
}

#[cfg(test)]
static FAIL_INSTALL_PATHS: std::sync::LazyLock<std::sync::Mutex<HashSet<PathBuf>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(HashSet::new()));
#[cfg(test)]
static FAIL_RESTORE_PATHS: std::sync::LazyLock<std::sync::Mutex<HashSet<PathBuf>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(HashSet::new()));

fn load_persisted(path: &Path) -> Result<AgentInner, String> {
    if path.is_dir() {
        return Err(format!(
            "Failed to read agent event log '{}': path is a directory",
            path.display()
        ));
    }
    recover_interrupted_replace(path)?;
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(AgentInner::empty()),
        Err(err) => {
            return Err(format!(
                "Failed to read agent event log '{}': {err}",
                path.display()
            ));
        }
    };

    let mut parsed = Vec::new();
    let mut skipped = 0usize;
    let mut markers = 0usize;
    let mut floor_next = 0u64;
    for line in BufReader::new(file).lines() {
        let line = match line {
            Ok(line) => line,
            Err(err) => {
                return Err(format!(
                    "Failed to read agent event log '{}': {err}",
                    path.display()
                ));
            }
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(event) = serde_json::from_str::<AgentEvent>(line) {
            if event.seq > 0 && !event.id.is_empty() {
                parsed.push(event);
                continue;
            }
        }
        if let Ok(marker) = serde_json::from_str::<CursorMarker>(line) {
            if marker.record == "cursor" && marker.next_seq > 0 {
                markers += 1;
                floor_next = floor_next.max(marker.next_seq);
                continue;
            }
        }
        skipped += 1;
        tracing::warn!(
            "skipping invalid agent event log line in {}",
            path.display()
        );
    }

    let ordered = parsed.windows(2).all(|pair| pair[0].seq < pair[1].seq);
    let max_seq = parsed.iter().map(|event| event.seq).max().unwrap_or(0);
    parsed.sort_by(|left, right| left.seq.cmp(&right.seq).then(left.id.cmp(&right.id)));

    let mut seen_ids = HashSet::new();
    let mut kept = Vec::new();
    for event in parsed {
        if !seen_ids.insert(event.id.clone()) {
            skipped += 1;
            continue;
        }
        if kept.last().map(|previous: &AgentEvent| previous.seq) == Some(event.seq) {
            skipped += 1;
            seen_ids.remove(&event.id);
            continue;
        }
        kept.push(event);
    }
    if kept.len() > AGENT_EVENT_CAPACITY {
        let excess = kept.len() - AGENT_EVENT_CAPACITY;
        kept.drain(0..excess);
        skipped += excess;
    }

    let next_seq = max_seq.saturating_add(1).max(floor_next).max(1);
    let dirty = skipped > 0 || markers != 1 || floor_next != next_seq || !ordered;
    let ids = kept
        .iter()
        .map(|event| (event.id.clone(), event.seq))
        .collect();
    let events = VecDeque::from(kept);
    if dirty {
        if let Err(err) = write_events_atomic(path, next_seq, &events) {
            return Err(format!(
                "Failed to compact agent event log '{}': {err}",
                path.display()
            ));
        }
    }

    // The official file is readable. Leftover backups are from an earlier swap.
    discard_recovery_leftovers(path);
    Ok(AgentInner {
        next_seq,
        events,
        ids,
    })
}

fn backup_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("events.jsonl");
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    parent.join(format!("{name}.bak"))
}

fn parent_dir(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

fn tmp_prefix(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("events.jsonl");
    format!(".{name}.geminilink.tmp.")
}

fn list_tmp_files(path: &Path) -> Vec<PathBuf> {
    let prefix = tmp_prefix(path);
    let Ok(entries) = fs::read_dir(parent_dir(path)) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|candidate| {
            candidate
                .file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.starts_with(&prefix))
                .unwrap_or(false)
        })
        .collect()
}

fn file_mtime(path: &Path) -> SystemTime {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn snapshot_is_complete(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    if bytes.is_empty() || !bytes.ends_with(b"\n") {
        return false;
    }
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return false;
    };
    let mut saw_marker = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(marker) = serde_json::from_str::<CursorMarker>(line) {
            if marker.record == "cursor" && marker.next_seq > 0 {
                saw_marker = true;
                continue;
            }
        }
        if let Ok(event) = serde_json::from_str::<AgentEvent>(line) {
            if event.seq > 0 && !event.id.is_empty() {
                continue;
            }
        }
        return false;
    }
    saw_marker
}

fn snapshot_marker_next(path: &Path) -> u64 {
    let Ok(text) = fs::read_to_string(path) else {
        return 0;
    };
    for line in text.lines() {
        if let Ok(marker) = serde_json::from_str::<CursorMarker>(line.trim()) {
            if marker.record == "cursor" && marker.next_seq > 0 {
                return marker.next_seq;
            }
        }
    }
    0
}

/// Fill in a missing official log. Precedence:
/// 1. A present official file is left untouched here. It is used only after a
///    successful read; leftovers are removed then. If that read fails, `.bak`
///    and temp files stay in place and startup fails.
/// 2. If the official path is missing, restore a complete `<filename>.bak`.
///    That file is the last snapshot that was installed. A temp file beside it
///    was not installed, and the caller was not told the new cursor was saved.
///    An incomplete backup is left in place and is not treated as history.
/// 3. Otherwise restore the complete temp snapshot with the highest cursor.
///    A truncated temp file is not history.
fn recover_interrupted_replace(path: &Path) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }

    let backup = backup_path(path);
    // A truncated backup must not hide a complete temp snapshot or be parsed
    // into events that were never a durable log.
    if snapshot_is_complete(&backup) {
        return fs::rename(&backup, path).map_err(|err| {
            format!(
                "Failed to recover agent event log '{}' from '{}': {err}",
                path.display(),
                backup.display()
            )
        });
    }

    let mut complete_tmps: Vec<PathBuf> = list_tmp_files(path)
        .into_iter()
        .filter(|tmp| snapshot_is_complete(tmp))
        .collect();
    complete_tmps.sort_by(|left, right| {
        snapshot_marker_next(left)
            .cmp(&snapshot_marker_next(right))
            .then_with(|| file_mtime(left).cmp(&file_mtime(right)))
    });
    if let Some(tmp) = complete_tmps.pop() {
        return fs::rename(&tmp, path).map_err(|err| {
            format!(
                "Failed to recover agent event log '{}' from '{}': {err}",
                path.display(),
                tmp.display()
            )
        });
    }
    Ok(())
}

fn discard_recovery_leftovers(path: &Path) {
    let backup = backup_path(path);
    if backup.exists() {
        let _ = fs::remove_file(&backup);
    }
    for tmp in list_tmp_files(path) {
        let _ = fs::remove_file(tmp);
    }
}

#[cfg(test)]
fn failpoint_matches(slot: &std::sync::Mutex<HashSet<PathBuf>>, path: &Path) -> bool {
    slot.lock()
        .unwrap_or_else(|err| err.into_inner())
        .contains(path)
}

#[cfg(test)]
fn arm_failpoint(slot: &std::sync::Mutex<HashSet<PathBuf>>, path: &Path) {
    slot.lock()
        .unwrap_or_else(|err| err.into_inner())
        .insert(path.to_path_buf());
}

#[cfg(test)]
fn clear_failpoint(slot: &std::sync::Mutex<HashSet<PathBuf>>, path: &Path) {
    slot.lock()
        .unwrap_or_else(|err| err.into_inner())
        .remove(path);
}

fn rename_install(from: &Path, to: &Path) -> Result<(), std::io::Error> {
    #[cfg(test)]
    if failpoint_matches(&FAIL_INSTALL_PATHS, to) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "injected install failure",
        ));
    }
    fs::rename(from, to)
}

fn rename_restore(from: &Path, to: &Path) -> Result<(), std::io::Error> {
    #[cfg(test)]
    if failpoint_matches(&FAIL_RESTORE_PATHS, to) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "injected restore failure",
        ));
    }
    fs::rename(from, to)
}

fn ensure_parent(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|err| {
                format!(
                    "Failed to create agent event log directory '{}': {err}",
                    parent.display()
                )
            })?;
        }
    }
    Ok(())
}

/// Install a full snapshot of the retained window.
///
/// The first line is the next cursor (`{"record":"cursor","next_seq":N}`);
/// every following line is one event. The temp file is fsynced, then any
/// existing log is renamed to a sibling `.bak` and the temp file takes its
/// place. The official file is never deleted first. A failed install moves
/// `.bak` back when it can.
fn write_events_atomic(
    path: &Path,
    next_seq: u64,
    events: &VecDeque<AgentEvent>,
) -> Result<(), String> {
    ensure_parent(path)?;
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let tmp_path = parent.join(format!(
        ".{}.geminilink.tmp.{}",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("events.jsonl"),
        uuid::Uuid::new_v4().simple()
    ));

    let write_result = (|| -> Result<(), String> {
        let mut file = File::create(&tmp_path)
            .map_err(|err| format!("Failed to create temp event log: {err}"))?;
        let marker = json!({ "record": "cursor", "next_seq": next_seq });
        writeln!(file, "{marker}")
            .map_err(|err| format!("Failed to write cursor marker: {err}"))?;
        for event in events {
            let line = serde_json::to_string(event)
                .map_err(|err| format!("Failed to encode agent event: {err}"))?;
            writeln!(file, "{line}")
                .map_err(|err| format!("Failed to write agent event: {err}"))?;
        }
        file.flush()
            .map_err(|err| format!("Failed to flush agent event log: {err}"))?;
        file.sync_all()
            .map_err(|err| format!("Failed to sync agent event log: {err}"))?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = install_snapshot(&tmp_path, path) {
        // Drop the temp file only when the previous log is still in place.
        if path.exists() {
            let _ = fs::remove_file(&tmp_path);
        }
        return Err(err);
    }
    Ok(())
}

/// Replace `dest` with `tmp` without deleting the only remaining copy.
///
/// The previous file is moved to `*.bak` first. If installing `tmp` fails, the
/// backup is moved back. A crash between those renames leaves `.bak` or a
/// finished temp file for `load_persisted` to recover.
fn install_snapshot(tmp: &Path, dest: &Path) -> Result<(), String> {
    let backup = backup_path(dest);
    if !dest.exists() {
        rename_install(tmp, dest).map_err(|err| {
            format!(
                "Failed to install agent event log '{}': {err}. Temp file kept at '{}'",
                dest.display(),
                tmp.display()
            )
        })?;
        // The installed snapshot is the new official log. A sibling backup is
        // the previous copy and is only useful while the official path is missing.
        let _ = fs::remove_file(&backup);
        return Ok(());
    }

    if backup.exists() {
        fs::remove_file(&backup).map_err(|err| {
            format!(
                "Failed to clear stale agent event backup '{}': {err}",
                backup.display()
            )
        })?;
    }

    fs::rename(dest, &backup).map_err(|err| {
        format!(
            "Failed to move agent event log '{}' aside: {err}",
            dest.display()
        )
    })?;

    if let Err(err) = rename_install(tmp, dest) {
        match rename_restore(&backup, dest) {
            Ok(()) => {
                return Err(format!(
                    "Failed to install agent event log '{}' ({err}); restored the previous log",
                    dest.display()
                ));
            }
            Err(restore_err) => {
                return Err(format!(
                    "Failed to install agent event log '{}' ({err}) and failed to restore backup '{}' ({restore_err}). The backup and temp file were left in place.",
                    dest.display(),
                    backup.display()
                ));
            }
        }
    }

    let _ = fs::remove_file(&backup);
    Ok(())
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
    let outcome = match state.agent.append(event).await {
        Ok(outcome) => outcome,
        Err(message) => return err_json(StatusCode::SERVICE_UNAVAILABLE, message),
    };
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
    let outcome = match state.agent.append(event).await {
        Ok(outcome) => outcome,
        Err(message) => return err_json(StatusCode::SERVICE_UNAVAILABLE, message),
    };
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
    use std::io::Write;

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

    fn temp_event_log() -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "geminilink-events-{}-{}.jsonl",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ))
    }

    fn persisted_snapshot(path: &std::path::Path) -> (u64, Vec<AgentEvent>) {
        let raw = std::fs::read_to_string(path).unwrap();
        let mut next_seq = 0u64;
        let mut events = Vec::new();
        for line in raw.lines().filter(|line| !line.trim().is_empty()) {
            if let Ok(marker) = serde_json::from_str::<super::CursorMarker>(line) {
                if marker.record == "cursor" {
                    next_seq = marker.next_seq;
                    continue;
                }
            }
            let event: AgentEvent = serde_json::from_str(line).unwrap();
            events.push(event);
        }
        (next_seq, events)
    }

    #[tokio::test]
    async fn appends_and_reads_events_by_cursor() {
        let store = AgentStore::new();
        let first = store
            .append(test_event("one", "hello"))
            .await
            .unwrap()
            .event;
        let second = store
            .append(test_event("two", "world"))
            .await
            .unwrap()
            .event;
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
        assert!(
            !store
                .append(test_event("same", "first"))
                .await
                .unwrap()
                .deduplicated
        );
        assert!(
            store
                .append(test_event("same", "retry"))
                .await
                .unwrap()
                .deduplicated
        );
        let page = store.events_after(0, 100).await;
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].content, "first");
    }

    #[tokio::test]
    async fn future_cursor_is_clamped_to_latest_without_replay() {
        let store = AgentStore::new();
        store.append(test_event("one", "hello")).await.unwrap();
        store.append(test_event("two", "world")).await.unwrap();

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
                .await
                .unwrap();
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
                .await
                .unwrap();
        }
        let page = store.events_after(0, 2).await;
        assert_eq!(page.events.len(), 2);
        assert_eq!(page.cursor, 2);
        assert!(page.has_more);
    }

    #[tokio::test]
    async fn persisted_events_survive_restart_and_cursors_stay_monotonic() {
        let path = temp_event_log();
        let store = AgentStore::open(&path).unwrap();
        let first = store
            .append(test_event("one", "hello"))
            .await
            .unwrap()
            .event;
        let mut operation = test_event("op-1", "ran cargo test");
        operation.kind = "operation".to_string();
        operation.status = "completed".to_string();
        operation.operation = Some(json!({
            "action": "exec",
            "target": "cargo test",
            "status": "completed",
            "output": "ok"
        }));
        let second = store.append(operation).await.unwrap().event;
        assert_eq!(first.seq, 1);
        assert_eq!(second.seq, 2);
        drop(store);

        let (next_seq, records) = persisted_snapshot(&path);
        assert_eq!(next_seq, 3);
        assert_eq!(records.len(), 2);
        assert_eq!(records[1].kind, "operation");
        assert_eq!(
            records[1].operation.as_ref().unwrap()["target"],
            "cargo test"
        );

        // A fresh desktop client polls from cursor 0 and rebuilds the session.
        let restored = AgentStore::open(&path).unwrap();
        let recovered = restored.events_after(0, 100).await;
        assert!(!recovered.reset);
        assert_eq!(recovered.events.len(), 2);
        assert_eq!(recovered.events[0].content, "hello");
        assert_eq!(recovered.events[1].id, "op-1");
        assert_eq!(
            recovered.events[1].operation.as_ref().unwrap()["output"],
            "ok"
        );
        assert_eq!(recovered.latest_cursor, 2);

        // A client already caught up, and an agent using after=latest, must not
        // see those retained events as new work.
        let caught_up = restored.events_after(second.seq, 100).await;
        assert!(caught_up.events.is_empty());
        assert_eq!(caught_up.cursor, second.seq);
        assert!(!caught_up.reset);
        let latest = restored.events_after(u64::MAX, 100).await;
        assert!(latest.events.is_empty());
        assert_eq!(latest.cursor, second.seq);
        assert_eq!(latest.latest_cursor, second.seq);

        let third = restored
            .append(test_event("three", "next"))
            .await
            .unwrap()
            .event;
        assert_eq!(third.seq, second.seq + 1);
        let follow = restored.events_after(second.seq, 1).await;
        assert_eq!(follow.events.len(), 1);
        assert_eq!(follow.events[0].seq, third.seq);
        assert!(!follow.has_more);
        drop(restored);

        let again = AgentStore::open(&path).unwrap();
        let tip = again.events_after(u64::MAX, 100).await;
        assert_eq!(tip.latest_cursor, third.seq);
        assert!(tip.events.is_empty());
        let fourth = again
            .append(test_event("four", "more"))
            .await
            .unwrap()
            .event;
        assert_eq!(fourth.seq, third.seq + 1);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn retention_window_is_compacted_and_cursor_continues() {
        let path = temp_event_log();
        let store = AgentStore::open(&path).unwrap();
        for index in 0..(AGENT_EVENT_CAPACITY + 5) {
            store
                .append(test_event(&format!("event-{index}"), "x"))
                .await
                .unwrap();
        }
        let latest_before = store.events_after(u64::MAX, 1).await.latest_cursor;
        assert_eq!(latest_before, (AGENT_EVENT_CAPACITY + 5) as u64);
        let (next_seq, records) = persisted_snapshot(&path);
        assert_eq!(records.len(), AGENT_EVENT_CAPACITY);
        assert_eq!(
            records[0].seq,
            latest_before - AGENT_EVENT_CAPACITY as u64 + 1
        );
        assert_eq!(records.last().unwrap().seq, latest_before);
        assert_eq!(next_seq, latest_before + 1);
        drop(store);

        let restored = AgentStore::open(&path).unwrap();
        let page = restored.events_after(0, MAX_EVENT_LIMIT).await;
        assert!(page.reset);
        assert!(!page.events.is_empty());
        assert!(page.has_more);
        assert_eq!(
            page.oldest_cursor,
            latest_before - AGENT_EVENT_CAPACITY as u64 + 1
        );
        assert_eq!(page.latest_cursor, latest_before);

        let caught_up = restored.events_after(latest_before, 10).await;
        assert!(caught_up.events.is_empty());
        assert_eq!(caught_up.cursor, latest_before);
        assert!(!caught_up.reset);

        let next = restored
            .append(test_event("after-restart", "y"))
            .await
            .unwrap()
            .event;
        assert_eq!(next.seq, latest_before + 1);
        let follow = restored.events_after(latest_before, 10).await;
        assert_eq!(follow.events.len(), 1);
        assert_eq!(follow.events[0].seq, next.seq);
        let (next_seq, records) = persisted_snapshot(&path);
        assert_eq!(records.len(), AGENT_EVENT_CAPACITY);
        assert_eq!(next_seq, next.seq + 1);
        assert_eq!(records.last().unwrap().id, "after-restart");
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn duplicate_id_is_deduped_after_restart() {
        let path = temp_event_log();
        let store = AgentStore::open(&path).unwrap();
        assert!(
            !store
                .append(test_event("same", "first"))
                .await
                .unwrap()
                .deduplicated
        );
        drop(store);

        let restored = AgentStore::open(&path).unwrap();
        let retry = restored.append(test_event("same", "retry")).await.unwrap();
        assert!(retry.deduplicated);
        assert_eq!(retry.event.content, "first");
        assert_eq!(retry.event.seq, 1);
        let page = restored.events_after(0, 10).await;
        assert_eq!(page.events.len(), 1);
        let next = restored
            .append(test_event("other", "second"))
            .await
            .unwrap()
            .event;
        assert_eq!(next.seq, 2);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn corrupt_lines_do_not_rewind_the_cursor() {
        let path = temp_event_log();
        let store = AgentStore::open(&path).unwrap();
        store.append(test_event("one", "first")).await.unwrap();
        drop(store);

        let mut extra = test_event("one", "retry");
        extra.seq = 5;
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        writeln!(file, "{}", serde_json::to_string(&extra).unwrap()).unwrap();
        writeln!(file, "not-json").unwrap();
        file.sync_all().unwrap();
        drop(file);

        let restored = AgentStore::open(&path).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("not-json"));
        assert!(!raw.contains("retry"));
        assert!(raw.contains("\"next_seq\":6"));
        let page = restored.events_after(0, 10).await;
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].content, "first");
        assert_eq!(page.events[0].seq, 1);
        let next = restored
            .append(test_event("two", "next"))
            .await
            .unwrap()
            .event;
        assert_eq!(next.seq, 6);
        let follow = restored.events_after(1, 10).await;
        assert_eq!(follow.events.len(), 1);
        assert_eq!(follow.events[0].seq, 6);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn cursor_marker_alone_keeps_sequence_monotonic() {
        let path = temp_event_log();
        std::fs::write(&path, "{\"record\":\"cursor\",\"next_seq\":80}\n").unwrap();
        let store = AgentStore::open(&path).unwrap();
        let event = store
            .append(test_event("fresh", "after-restart"))
            .await
            .unwrap()
            .event;
        assert_eq!(event.seq, 80);
        let replay = store.events_after(event.seq, 10).await;
        assert!(replay.events.is_empty());
        assert_eq!(replay.cursor, event.seq);
        let recovered = store.events_after(0, 10).await;
        assert_eq!(recovered.events.len(), 1);
        assert_eq!(recovered.events[0].id, "fresh");
        assert_eq!(recovered.events[0].seq, 80);
        let _ = std::fs::remove_file(&path);
    }

    #[cfg(unix)]
    fn set_mode(path: &std::path::Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(path).unwrap().permissions();
        perms.set_mode(mode);
        std::fs::set_permissions(path, perms).unwrap();
    }

    #[cfg(unix)]
    struct RestorePerms<'a> {
        path: &'a std::path::Path,
        mode: u32,
    }

    #[cfg(unix)]
    impl Drop for RestorePerms<'_> {
        fn drop(&mut self) {
            if std::fs::metadata(self.path).is_ok() {
                set_mode(self.path, self.mode);
            }
        }
    }

    struct ResetFailpoints<'a> {
        path: &'a std::path::Path,
    }

    impl Drop for ResetFailpoints<'_> {
        fn drop(&mut self) {
            super::clear_failpoint(&super::FAIL_INSTALL_PATHS, self.path);
            super::clear_failpoint(&super::FAIL_RESTORE_PATHS, self.path);
        }
    }

    fn backup_of(path: &std::path::Path) -> std::path::PathBuf {
        let name = path.file_name().unwrap().to_string_lossy();
        path.with_file_name(format!("{name}.bak"))
    }

    fn event_with_seq(id: &str, content: &str, seq: u64) -> AgentEvent {
        let mut event = test_event(id, content);
        event.seq = seq;
        event
    }

    fn write_snapshot(path: &std::path::Path, next_seq: u64, events: &[AgentEvent]) {
        let mut body = format!("{{\"record\":\"cursor\",\"next_seq\":{next_seq}}}\n");
        for event in events {
            body.push_str(&serde_json::to_string(event).unwrap());
            body.push('\n');
        }
        std::fs::write(path, body).unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn unreadable_existing_log_fails_open_without_replacing_it() {
        let path = temp_event_log();
        let store = AgentStore::open(&path).unwrap();
        store.append(test_event("one", "secret")).await.unwrap();
        drop(store);
        let before = std::fs::read(&path).unwrap();
        let bak = backup_of(&path);
        std::fs::write(&bak, b"backup-must-survive\n").unwrap();
        let _restore = RestorePerms {
            path: &path,
            mode: 0o644,
        };
        set_mode(&path, 0o000);
        let err = AgentStore::open(&path).unwrap_err();
        assert!(err.contains("Failed to read"), "{err}");
        set_mode(&path, 0o644);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(std::fs::read(&bak).unwrap(), b"backup-must-survive\n");
        let _ = std::fs::remove_file(&bak);
        drop(_restore);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn opening_a_directory_does_not_replace_it() {
        let dir = std::env::temp_dir().join(format!(
            "geminilink-dir-log-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let err = AgentStore::open(&dir).unwrap_err();
        assert!(err.contains("Failed to read"), "{err}");
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn persist_failure_rolls_back_memory_and_keeps_the_previous_log() {
        let dir =
            std::env::temp_dir().join(format!("geminilink-ro-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("events.jsonl");
        let store = AgentStore::open(&path).unwrap();
        store.append(test_event("one", "kept")).await.unwrap();
        let before = std::fs::read(&path).unwrap();
        let _restore = RestorePerms {
            path: &dir,
            mode: 0o755,
        };
        set_mode(&dir, 0o555);
        let err = store
            .append(test_event("two", "dropped"))
            .await
            .unwrap_err();
        assert!(!err.is_empty());
        set_mode(&dir, 0o755);
        let page = store.events_after(0, 10).await;
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].id, "one");
        assert_eq!(page.latest_cursor, 1);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        drop(store);

        let restored = AgentStore::open(&path).unwrap();
        let page = restored.events_after(0, 10).await;
        assert_eq!(page.latest_cursor, 1);
        let next = restored.append(test_event("three", "after")).await.unwrap();
        assert_eq!(next.event.seq, 2);
        drop(restored);
        drop(_restore);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn persist_failure_keeps_evicted_event_and_cursor() {
        let path = temp_event_log();
        let _reset = ResetFailpoints { path: &path };
        let events: Vec<AgentEvent> = (1..=AGENT_EVENT_CAPACITY)
            .map(|seq| event_with_seq(&format!("event-{seq}"), "x", seq as u64))
            .collect();
        write_snapshot(&path, AGENT_EVENT_CAPACITY as u64 + 1, &events);
        let store = AgentStore::open(&path).unwrap();
        let before = std::fs::read(&path).unwrap();
        super::arm_failpoint(&super::FAIL_INSTALL_PATHS, &path);
        let err = store
            .append(test_event("overflow", "nope"))
            .await
            .unwrap_err();
        super::clear_failpoint(&super::FAIL_INSTALL_PATHS, &path);
        assert!(err.contains("restored the previous log"), "{err}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(!backup_of(&path).exists());
        let page = store.events_after(0, 1).await;
        assert_eq!(page.oldest_cursor, 1);
        assert_eq!(page.events[0].id, "event-1");
        assert_eq!(page.latest_cursor, AGENT_EVENT_CAPACITY as u64);
        let caught_up = store.events_after(AGENT_EVENT_CAPACITY as u64, 10).await;
        assert!(caught_up.events.is_empty());
        let next = store.append(test_event("overflow", "yes")).await.unwrap();
        assert_eq!(next.event.seq, AGENT_EVENT_CAPACITY as u64 + 1);
        let page = store.events_after(0, 1).await;
        assert_eq!(page.oldest_cursor, 2);
        assert_eq!(page.events[0].id, "event-2");
        assert!(!backup_of(&path).exists());
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn failed_install_restores_the_previous_log_and_cursor() {
        let path = temp_event_log();
        let _reset = ResetFailpoints { path: &path };
        let store = AgentStore::open(&path).unwrap();
        store.append(test_event("one", "kept")).await.unwrap();
        let before = std::fs::read(&path).unwrap();
        super::arm_failpoint(&super::FAIL_INSTALL_PATHS, &path);
        let err = store.append(test_event("two", "nope")).await.unwrap_err();
        super::clear_failpoint(&super::FAIL_INSTALL_PATHS, &path);
        assert!(err.contains("restored the previous log"), "{err}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(!backup_of(&path).exists());
        let page = store.events_after(0, 10).await;
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].seq, 1);
        drop(store);

        let restored = AgentStore::open(&path).unwrap();
        let page = restored.events_after(0, 10).await;
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.latest_cursor, 1);
        let next = restored.append(test_event("three", "ok")).await.unwrap();
        assert_eq!(next.event.seq, 2);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn failed_install_and_restore_keeps_backup_and_temp() {
        let path = temp_event_log();
        let _reset = ResetFailpoints { path: &path };
        let store = AgentStore::open(&path).unwrap();
        store.append(test_event("one", "kept")).await.unwrap();
        super::arm_failpoint(&super::FAIL_INSTALL_PATHS, &path);
        super::arm_failpoint(&super::FAIL_RESTORE_PATHS, &path);
        let err = store
            .append(test_event("two", "durable-tmp"))
            .await
            .unwrap_err();
        super::clear_failpoint(&super::FAIL_INSTALL_PATHS, &path);
        super::clear_failpoint(&super::FAIL_RESTORE_PATHS, &path);
        assert!(err.contains("left in place"), "{err}");
        assert!(!path.exists());
        assert!(backup_of(&path).exists());
        let prefix = super::tmp_prefix(&path);
        let parent = path.parent().unwrap();
        let tmp_count = std::fs::read_dir(parent)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
            .count();
        assert!(
            tmp_count >= 1,
            "temp snapshot should survive a failed restore"
        );
        let page = store.events_after(0, 10).await;
        assert_eq!(page.events.len(), 1);

        let recovered = AgentStore::open(&path).unwrap();
        let page = recovered.events_after(0, 10).await;
        // `.bak` is the last installed snapshot. The temp file was not
        // installed, and the failed append did not publish its cursor.
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].id, "one");
        assert_eq!(page.latest_cursor, 1);
        let next = recovered
            .append(test_event("three", "after"))
            .await
            .unwrap();
        assert_eq!(next.event.seq, 2);
        assert!(path.is_file());
        assert!(!backup_of(&path).exists());
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn startup_recovers_backup_or_complete_temp_snapshots() {
        let dir = std::env::temp_dir().join(format!(
            "geminilink-recover-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("events.jsonl");
        let bak = dir.join("events.jsonl.bak");
        let partial = dir.join(".events.jsonl.geminilink.tmp.partial");
        let finished = dir.join(".events.jsonl.geminilink.tmp.done");

        write_snapshot(&bak, 2, &[event_with_seq("one", "from-bak", 1)]);
        std::fs::write(
            &partial,
            b"{\"record\":\"cursor\",\"next_seq\":9}\n{\"seq\":",
        )
        .unwrap();
        let store = AgentStore::open(&path).unwrap();
        let page = store.events_after(0, 10).await;
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].content, "from-bak");
        assert_eq!(page.latest_cursor, 1);
        assert!(path.is_file());
        assert!(!bak.exists());
        assert!(!partial.exists());
        drop(store);
        let _ = std::fs::remove_file(&path);

        write_snapshot(&bak, 2, &[event_with_seq("one", "from-bak", 1)]);
        write_snapshot(
            &finished,
            5,
            &[
                event_with_seq("one", "from-tmp", 1),
                event_with_seq("two", "newer", 4),
            ],
        );
        let store = AgentStore::open(&path).unwrap();
        let page = store.events_after(0, 10).await;
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].content, "from-bak");
        assert_eq!(page.latest_cursor, 1);
        assert!(path.is_file());
        assert!(!bak.exists());
        assert!(!finished.exists());
        let next = store
            .append(test_event("three", "continued"))
            .await
            .unwrap();
        assert_eq!(next.event.seq, 2);
        assert!(!backup_of(&path).exists());
        drop(store);
        let _ = std::fs::remove_file(&path);

        write_snapshot(
            &finished,
            5,
            &[
                event_with_seq("one", "from-tmp", 1),
                event_with_seq("two", "newer", 4),
            ],
        );
        assert!(!bak.exists());
        let store = AgentStore::open(&path).unwrap();
        let page = store.events_after(0, 10).await;
        assert_eq!(page.events.len(), 2);
        assert_eq!(page.events[1].content, "newer");
        let next = store.append(test_event("four", "after-tmp")).await.unwrap();
        assert_eq!(next.event.seq, 5);
        let before = std::fs::read(&path).unwrap();
        drop(store);

        write_snapshot(&bak, 99, &[event_with_seq("ghost", "nope", 90)]);
        std::fs::write(&finished, "{\"record\":\"cursor\",\"next_seq\":8}\n").unwrap();
        let store = AgentStore::open(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(!bak.exists());
        assert!(!finished.exists());
        assert_eq!(store.events_after(0, 10).await.latest_cursor, 5);
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn incomplete_backup_does_not_replace_a_complete_temp_log() {
        let dir = std::env::temp_dir().join(format!(
            "geminilink-incomplete-bak-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("events.jsonl");
        let bak = dir.join("events.jsonl.bak");
        let tmp = dir.join(".events.jsonl.geminilink.tmp.complete");
        std::fs::write(&bak, "truncated-backup").unwrap();
        write_snapshot(&tmp, 4, &[event_with_seq("kept", "from-tmp", 3)]);

        let store = AgentStore::open(&path).unwrap();
        let page = store.events_after(0, 10).await;
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].id, "kept");
        assert_eq!(page.events[0].seq, 3);
        let next = store.append(test_event("next", "after")).await.unwrap();
        assert_eq!(next.event.seq, 4);
        drop(store);

        std::fs::remove_file(&path).unwrap();
        let _ = std::fs::remove_file(&bak);
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(&bak, "not a log\n").unwrap();
        let empty = AgentStore::open(&path).unwrap();
        assert!(bak.exists());
        let created = empty.append(test_event("fresh", "start")).await.unwrap();
        assert_eq!(created.event.seq, 1);
        let page = empty.events_after(0, 10).await;
        assert_eq!(page.events.len(), 1);
        assert_eq!(page.events[0].id, "fresh");
        drop(empty);
        let _ = std::fs::remove_dir_all(&dir);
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
                agent_event_log_path: audit_path.with_extension("events.jsonl"),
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
                agent_event_log_path: audit_path.with_extension("events.jsonl"),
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

    #[tokio::test]
    async fn http_persist_failure_is_not_accepted() {
        use crate::api::build_router;
        use crate::audit::AuditLogger;
        use crate::config::{AppConfig, RootConfig, TokenConfig};
        use crate::exec::ExecManager;
        use crate::tunnel::TunnelState;
        use axum::body::{to_bytes, Body};
        use axum::http::Request;
        use tower::ServiceExt;

        let secret = "test-secret-with-enough-length";
        let dir = std::env::temp_dir().join(format!(
            "geminilink-http-persist-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let log_path = dir.join("events.jsonl");
        let audit_path = dir.join("audit.jsonl");
        let _reset = ResetFailpoints { path: &log_path };
        let state = Arc::new(AppState {
            config: AppConfig {
                device_name: "test-device".into(),
                bind_addr: "127.0.0.1:0".into(),
                audit_log_path: audit_path.clone(),
                agent_event_log_path: log_path.clone(),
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
            audit: AuditLogger::new(audit_path.clone()),
            exec: ExecManager::new(),
            agent: AgentStore::open(&log_path).unwrap(),
            tunnel: Arc::new(RwLock::new(TunnelState {
                mode: "none".into(),
                public_url: None,
                status: "disabled".into(),
            })),
        });
        let app = build_router(state);

        let accepted = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/agent/messages")
                    .header("authorization", format!("Bearer {}", secret))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"id":"user-http-ok","role":"user","content":"kept"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(accepted.status(), StatusCode::ACCEPTED);

        super::arm_failpoint(&super::FAIL_INSTALL_PATHS, &log_path);
        let failed_message = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/agent/messages")
                    .header("authorization", format!("Bearer {}", secret))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"id":"user-http-fail","role":"user","content":"not queued"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(failed_message.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = to_bytes(failed_message.into_body(), usize::MAX)
            .await
            .unwrap();
        let payload: Value = serde_json::from_slice(&body).unwrap();
        assert!(payload["error"]
            .as_str()
            .unwrap()
            .contains("Failed to install"));

        let failed_event = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/agent/events")
                    .header("authorization", format!("Bearer {}", secret))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"id":"assistant-http-fail","type":"message","role":"assistant","content":"not queued"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(failed_event.status(), StatusCode::SERVICE_UNAVAILABLE);

        let duplicate = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/agent/messages")
                    .header("authorization", format!("Bearer {}", secret))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"id":"user-http-ok","role":"user","content":"retry"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(duplicate.status(), StatusCode::ACCEPTED);
        let body = to_bytes(duplicate.into_body(), usize::MAX).await.unwrap();
        let payload: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(payload["deduplicated"], true);
        assert_eq!(payload["cursor"], 1);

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
        assert_eq!(payload["events"].as_array().unwrap().len(), 1);
        assert_eq!(payload["events"][0]["id"], "user-http-ok");
        assert_eq!(payload["latest_cursor"], 1);

        let audit = std::fs::read_to_string(&audit_path).unwrap_or_default();
        assert!(audit.contains("user-http-ok"));
        assert!(!audit.contains("user-http-fail"));
        assert!(!audit.contains("assistant-http-fail"));
        assert!(log_path.is_file());
        assert!(!backup_of(&log_path).exists());

        super::clear_failpoint(&super::FAIL_INSTALL_PATHS, &log_path);
        let retried = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/agent/messages")
                    .header("authorization", format!("Bearer {}", secret))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"id":"user-http-next","role":"user","content":"after"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(retried.status(), StatusCode::ACCEPTED);
        let body = to_bytes(retried.into_body(), usize::MAX).await.unwrap();
        let payload: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(payload["cursor"], 2);
        assert_eq!(payload["deduplicated"], false);
        assert!(!backup_of(&log_path).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

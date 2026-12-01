use chrono::Utc;
use serde::Serialize;
use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize)]
pub struct AuditEntry {
    pub ts: String,
    pub token_id: String,
    pub token_name: String,
    pub action: String,
    pub target: String,
    pub status: String,
    pub bytes: usize,
    pub duration_ms: u128,
}

pub struct AuditLogger {
    file_path: PathBuf,
    recent: Mutex<VecDeque<AuditEntry>>,
}

impl AuditLogger {
    pub fn new(file_path: PathBuf) -> Self {
        Self {
            file_path,
            recent: Mutex::new(VecDeque::with_capacity(200)),
        }
    }

    pub fn record(
        &self,
        token_id: &str,
        token_name: &str,
        action: &str,
        target: &str,
        status: &str,
        bytes: usize,
        duration_ms: u128,
    ) {
        let entry = AuditEntry {
            ts: Utc::now().to_rfc3339(),
            token_id: token_id.to_string(),
            token_name: token_name.to_string(),
            action: action.to_string(),
            target: target.to_string(),
            status: status.to_string(),
            bytes,
            duration_ms,
        };

        if let Ok(line) = serde_json::to_string(&entry) {
            if let Ok(mut f) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.file_path)
            {
                let _ = writeln!(f, "{}", line);
            }
        }

        if let Ok(mut q) = self.recent.lock() {
            if q.len() >= 200 {
                q.pop_front();
            }
            q.push_back(entry);
        }
    }

    pub fn recent_entries(&self) -> Vec<AuditEntry> {
        self.recent
            .lock()
            .map(|q| q.iter().rev().cloned().collect())
            .unwrap_or_default()
    }
}

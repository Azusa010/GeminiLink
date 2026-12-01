use chrono::Utc;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{oneshot, Mutex};
use tokio::time::{timeout, Duration};

#[derive(Debug, Clone, Serialize)]
pub struct ExecJob {
    pub job_id: String,
    pub command: String,
    pub cwd: String,
    pub status: String, // "running" | "completed" | "failed" | "timed_out" | "cancelled"
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub started_at: String,
    pub finished_at: Option<String>,
}

pub struct ExecManager {
    jobs: Arc<Mutex<HashMap<String, ExecJob>>>,
    cancellers: Arc<Mutex<HashMap<String, oneshot::Sender<()>>>>,
}

impl ExecManager {
    pub fn new() -> Self {
        Self {
            jobs: Arc::new(Mutex::new(HashMap::new())),
            cancellers: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn is_command_allowed(command: &str, allowlist: &[String]) -> bool {
        let trimmed = command.trim();
        if trimmed.is_empty() {
            return false;
        }
        // Explicit wildcard opt-in ("*") allows any non-empty command (including pipes/chaining).
        if allowlist.iter().any(|a| a.trim() == "*") {
            return true;
        }
        // Reject shell chaining / redirection operators that could bypass prefix allowlists.
        let dangerous = ["&&", "||", ";", "|", "`", "$(", ">", "<", "\n", "\r"];
        if dangerous.iter().any(|op| trimmed.contains(op)) {
            return false;
        }
        if allowlist.is_empty() {
            return false;
        }
        allowlist.iter().any(|allowed| {
            let a = allowed.trim();
            trimmed == a || trimmed.starts_with(&format!("{} ", a))
        })
    }

    pub async fn submit(&self, command: String, cwd: PathBuf, timeout_secs: u64) -> ExecJob {
        let job_id = uuid::Uuid::new_v4().to_string();
        let initial = ExecJob {
            job_id: job_id.clone(),
            command: command.clone(),
            cwd: cwd.display().to_string(),
            status: "running".to_string(),
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            started_at: Utc::now().to_rfc3339(),
            finished_at: None,
        };

        {
            let mut map = self.jobs.lock().await;
            map.insert(job_id.clone(), initial.clone());
        }

        let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
        {
            let mut c = self.cancellers.lock().await;
            c.insert(job_id.clone(), cancel_tx);
        }

        let jobs = self.jobs.clone();
        let cancellers = self.cancellers.clone();
        let id_clone = job_id.clone();

        tokio::spawn(async move {
            let result = run_scrubbed_command(&command, &cwd, timeout_secs, cancel_rx).await;
            {
                let mut c = cancellers.lock().await;
                c.remove(&id_clone);
            }
            let mut map = jobs.lock().await;
            if let Some(job) = map.get_mut(&id_clone) {
                job.status = result.status;
                job.exit_code = result.exit_code;
                job.stdout = result.stdout;
                job.stderr = result.stderr;
                job.finished_at = Some(Utc::now().to_rfc3339());
            }
        });

        initial
    }

    pub async fn get(&self, job_id: &str) -> Option<ExecJob> {
        let map = self.jobs.lock().await;
        map.get(job_id).cloned()
    }

    pub async fn cancel(&self, job_id: &str) -> bool {
        let mut c = self.cancellers.lock().await;
        if let Some(tx) = c.remove(job_id) {
            let _ = tx.send(());
            return true;
        }
        false
    }
}

struct RunResult {
    status: String,
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
}

async fn run_scrubbed_command(
    command: &str,
    cwd: &PathBuf,
    timeout_secs: u64,
    mut cancel_rx: oneshot::Receiver<()>,
) -> RunResult {
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", command]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    };

    cmd.current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    // Scrub common secret environment variables before spawning child process.
    for (k, _) in std::env::vars() {
        let upper = k.to_uppercase();
        if upper.contains("TOKEN")
            || upper.contains("SECRET")
            || upper.contains("API_KEY")
            || upper.contains("PASSWORD")
            || upper.contains("AWS_")
            || upper.contains("GITHUB_")
            || upper.contains("OPENAI_")
            || upper.contains("GEMINI_")
        {
            cmd.env_remove(&k);
        }
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return RunResult {
                status: "failed".to_string(),
                exit_code: None,
                stdout: String::new(),
                stderr: format!("Failed to spawn process: {}", e),
            };
        }
    };

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();

    let wait_fut = async {
        let status = child.wait().await;
        let mut out_buf = Vec::new();
        let mut err_buf = Vec::new();
        if let Some(ref mut s) = stdout_pipe {
            let _ = s.read_to_end(&mut out_buf).await;
        }
        if let Some(ref mut s) = stderr_pipe {
            let _ = s.read_to_end(&mut err_buf).await;
        }
        (status, out_buf, err_buf)
    };

    tokio::select! {
        _ = &mut cancel_rx => {
            let _ = child.kill().await;
            RunResult {
                status: "cancelled".to_string(),
                exit_code: None,
                stdout: String::new(),
                stderr: "Job cancelled by request".to_string(),
            }
        }
        res = timeout(Duration::from_secs(timeout_secs), wait_fut) => {
            match res {
                Ok((Ok(exit), out_buf, err_buf)) => {
                    let code = exit.code();
                    let status = if exit.success() { "completed" } else { "failed" }.to_string();
                    RunResult {
                        status,
                        exit_code: code,
                        stdout: truncate_output(&out_buf, 256 * 1024),
                        stderr: truncate_output(&err_buf, 128 * 1024),
                    }
                }
                Ok((Err(e), _, _)) => RunResult {
                    status: "failed".to_string(),
                    exit_code: None,
                    stdout: String::new(),
                    stderr: format!("Process wait error: {}", e),
                },
                Err(_) => {
                    let _ = child.kill().await;
                    RunResult {
                        status: "timed_out".to_string(),
                        exit_code: None,
                        stdout: String::new(),
                        stderr: format!("Command exceeded timeout of {}s", timeout_secs),
                    }
                }
            }
        }
    }
}

fn truncate_output(bytes: &[u8], max_len: usize) -> String {
    if bytes.len() <= max_len {
        String::from_utf8_lossy(bytes).to_string()
    } else {
        let mut s = String::from_utf8_lossy(&bytes[..max_len]).to_string();
        s.push_str("\n...[output truncated]");
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_command_allowlist() {
        let list = vec!["git status".into(), "cargo test".into()];
        assert!(ExecManager::is_command_allowed("git status", &list));
        assert!(ExecManager::is_command_allowed("git status -s", &list));
        assert!(!ExecManager::is_command_allowed("git status && del /f *", &list));
        assert!(!ExecManager::is_command_allowed("rm -rf /", &list));
    }

    #[test]
    fn test_wildcard_allowlist() {
        let list = vec!["*".into()];
        assert!(ExecManager::is_command_allowed(
            "git add . && git commit -m test && git push",
            &list
        ));
        assert!(!ExecManager::is_command_allowed("   ", &list));
    }
}

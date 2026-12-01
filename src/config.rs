use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_device_name")]
    pub device_name: String,
    #[serde(default = "default_bind_addr")]
    pub bind_addr: String,
    #[serde(default = "default_audit_log_path")]
    pub audit_log_path: PathBuf,
    /// JSONL file for the agent event stream. The newest 1000 events are restored on startup.
    #[serde(default = "default_agent_event_log_path")]
    pub agent_event_log_path: PathBuf,
    #[serde(default = "default_max_bytes")]
    pub max_read_bytes: usize,
    #[serde(default = "default_max_bytes")]
    pub max_write_bytes: usize,
    #[serde(default)]
    pub tunnel: TunnelConfig,
    pub tokens: Vec<TokenConfig>,
    #[serde(default = "default_blocked_patterns")]
    pub blocked_patterns: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TunnelConfig {
    /// "quick" (cloudflared trycloudflare.com), "ssh" (localhost.run auto-reconnect), "named" (Cloudflare token), or "none"
    #[serde(default = "default_tunnel_mode")]
    pub mode: String,
    #[serde(default = "default_cloudflared_bin")]
    pub cloudflared_bin: String,
    #[serde(default)]
    pub named_tunnel_token: Option<String>,
    #[serde(default)]
    pub public_url: Option<String>,
}

impl Default for TunnelConfig {
    fn default() -> Self {
        Self {
            mode: default_tunnel_mode(),
            cloudflared_bin: default_cloudflared_bin(),
            named_tunnel_token: None,
            public_url: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenConfig {
    pub id: String,
    pub name: String,
    pub secret: String,
    /// Agent event-bus scopes (`agent:read`, `agent:write`).
    ///
    /// Empty means the token keeps legacy read-write access. When any scope is
    /// present, bus access is limited to those scopes; `agent:write` includes
    /// read. Directory `roots` and `allow_exec` stay independent of these scopes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    pub roots: Vec<RootConfig>,
    #[serde(default)]
    pub allow_exec: bool,
    #[serde(default = "default_exec_timeout")]
    pub exec_timeout_secs: u64,
    #[serde(default)]
    pub exec_allowlist: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RootConfig {
    pub alias: String,
    pub path: PathBuf,
    #[serde(default)]
    pub read_only: bool,
}

fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Windows-PC".to_string())
}

fn default_bind_addr() -> String {
    "127.0.0.1:18790".to_string()
}

fn default_audit_log_path() -> PathBuf {
    PathBuf::from("geminilink-audit.jsonl")
}

fn default_agent_event_log_path() -> PathBuf {
    PathBuf::from("geminilink-events.jsonl")
}

fn default_max_bytes() -> usize {
    2 * 1024 * 1024 // 2 MiB
}

fn default_tunnel_mode() -> String {
    "quick".to_string()
}

fn default_cloudflared_bin() -> String {
    "cloudflared".to_string()
}

fn default_exec_timeout() -> u64 {
    60
}

fn default_blocked_patterns() -> Vec<String> {
    vec![
        "**/.env".into(),
        "**/.env.*".into(),
        "**/*.pem".into(),
        "**/*.key".into(),
        "**/.git/config".into(),
        "**/id_rsa".into(),
        "**/id_ed25519".into(),
    ]
}

impl AppConfig {
    pub fn load(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read config '{}': {}", path.display(), e))?;
        let cfg: AppConfig = serde_json::from_str(&raw)
            .map_err(|e| format!("Invalid JSON in '{}': {}", path.display(), e))?;
        if cfg.tokens.is_empty() {
            return Err("Config must define at least one token entry".to_string());
        }
        for t in &cfg.tokens {
            if t.secret.len() < 16 {
                return Err(format!(
                    "Token '{}' secret must be at least 16 characters long",
                    t.id
                ));
            }
            if t.roots.is_empty() {
                return Err(format!("Token '{}' must authorize at least one root", t.id));
            }
            crate::auth::validate_token_scopes(t)?;
        }
        Ok(cfg)
    }

    pub fn generate_default(root_path: PathBuf, allow_exec: bool) -> Self {
        let secret = format!(
            "glk_{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        Self {
            device_name: default_device_name(),
            bind_addr: default_bind_addr(),
            audit_log_path: default_audit_log_path(),
            agent_event_log_path: default_agent_event_log_path(),
            max_read_bytes: default_max_bytes(),
            max_write_bytes: default_max_bytes(),
            tunnel: TunnelConfig::default(),
            tokens: vec![TokenConfig {
                id: "gemini-default".to_string(),
                name: "Gemini Task".to_string(),
                secret,
                scopes: vec![
                    crate::auth::SCOPE_AGENT_READ.to_string(),
                    crate::auth::SCOPE_AGENT_WRITE.to_string(),
                ],
                roots: vec![RootConfig {
                    alias: "workspace".to_string(),
                    path: root_path,
                    read_only: false,
                }],
                allow_exec,
                exec_timeout_secs: default_exec_timeout(),
                exec_allowlist: vec![
                    "git status".into(),
                    "git diff".into(),
                    "git log".into(),
                    "cargo test".into(),
                    "cargo check".into(),
                    "pytest".into(),
                    "npm test".into(),
                ],
            }],
            blocked_patterns: default_blocked_patterns(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_temp_config(body: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "geminilink-config-test-{}.json",
            uuid::Uuid::new_v4().simple()
        ));
        fs::write(&path, body).unwrap();
        path
    }

    #[test]
    fn agent_event_log_path_defaults_when_missing() {
        let path = write_temp_config(
            r#"{
                "tokens": [{
                    "id": "gemini-default",
                    "name": "Gemini",
                    "secret": "0123456789abcdef",
                    "roots": [{"alias": "workspace", "path": "."}]
                }]
            }"#,
        );
        let cfg = AppConfig::load(&path).unwrap();
        let _ = fs::remove_file(&path);
        assert_eq!(
            cfg.agent_event_log_path,
            PathBuf::from("geminilink-events.jsonl")
        );
        assert_eq!(cfg.audit_log_path, PathBuf::from("geminilink-audit.jsonl"));
    }

    #[test]
    fn omitted_scopes_load_as_read_write() {
        let path = write_temp_config(
            r#"{
                "tokens": [{
                    "id": "legacy",
                    "name": "Legacy",
                    "secret": "0123456789abcdef",
                    "roots": [{"alias": "workspace", "path": "."}]
                }]
            }"#,
        );
        let cfg = AppConfig::load(&path).unwrap();
        let _ = fs::remove_file(&path);
        assert!(cfg.tokens[0].scopes.is_empty());
        assert!(crate::auth::allows_agent_read(&cfg.tokens[0]));
        assert!(crate::auth::allows_agent_write(&cfg.tokens[0]));
    }

    #[test]
    fn read_only_scope_loads_and_unknown_scope_is_rejected() {
        let path = write_temp_config(
            r#"{
                "tokens": [{
                    "id": "observer",
                    "name": "Observer",
                    "secret": "0123456789abcdef",
                    "scopes": ["agent:read"],
                    "roots": [{"alias": "workspace", "path": ".", "read_only": true}]
                }]
            }"#,
        );
        let cfg = AppConfig::load(&path).unwrap();
        let _ = fs::remove_file(&path);
        assert!(crate::auth::allows_agent_read(&cfg.tokens[0]));
        assert!(!crate::auth::allows_agent_write(&cfg.tokens[0]));

        let path = write_temp_config(
            r#"{
                "tokens": [{
                    "id": "typo",
                    "name": "Typo",
                    "secret": "0123456789abcdef",
                    "scopes": ["agent:reads"],
                    "roots": [{"alias": "workspace", "path": "."}]
                }]
            }"#,
        );
        let err = AppConfig::load(&path).unwrap_err();
        let _ = fs::remove_file(&path);
        assert!(err.contains("unknown scope"));
        assert!(err.contains("agent:reads"));
    }

    #[test]
    fn example_config_shows_agent_scopes() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("geminilink.example.json");
        let cfg = AppConfig::load(&path).expect("example config should load");
        let main = cfg
            .tokens
            .iter()
            .find(|token| token.id == "gemini-main")
            .unwrap();
        let observer = cfg
            .tokens
            .iter()
            .find(|token| token.id == "timeline-observer")
            .unwrap();
        assert!(crate::auth::allows_agent_read(main) && crate::auth::allows_agent_write(main));
        assert!(crate::auth::allows_agent_read(observer));
        assert!(!crate::auth::allows_agent_write(observer));
        assert!(observer.roots.iter().all(|root| root.read_only));
        assert!(!observer.allow_exec);
    }
}

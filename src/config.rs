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
            max_read_bytes: default_max_bytes(),
            max_write_bytes: default_max_bytes(),
            tunnel: TunnelConfig::default(),
            tokens: vec![TokenConfig {
                id: "gemini-default".to_string(),
                name: "Gemini Task".to_string(),
                secret,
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

mod agent;
mod api;
mod audit;
mod auth;
mod config;
mod exec;
mod path_guard;
mod tunnel;

use crate::agent::AgentStore;
use crate::api::{build_router, AppState};
use crate::audit::AuditLogger;
use crate::config::AppConfig;
use crate::exec::ExecManager;
use crate::tunnel::{spawn_tunnel, TunnelState};
use clap::Parser;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::info;

#[derive(Parser, Debug)]
#[command(
    name = "geminilink",
    version,
    about = "High-performance local file & command bridge for Gemini Task Mode + Antigravity dual-wielding"
)]
struct Cli {
    /// Path to JSON configuration file
    #[arg(short, long, default_value = "geminilink.json")]
    config: PathBuf,

    /// Generate a ready-to-use geminilink.json targeting the specified workspace directory
    #[arg(long)]
    init: Option<PathBuf>,

    /// Override tunnel mode from config ("quick", "ssh", "named", or "none")
    #[arg(long)]
    tunnel_mode: Option<String>,

    /// Disable automatic tunnel startup even if enabled in config
    #[arg(long)]
    no_tunnel: bool,

    /// Allow allowlisted command execution when using --init
    #[arg(long)]
    allow_exec: bool,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "geminilink=info".into()),
        )
        .init();

    let cli = Cli::parse();

    if let Some(root_dir) = cli.init {
        let abs_root = fs::canonicalize(&root_dir).unwrap_or(root_dir);
        let cfg = AppConfig::generate_default(abs_root, cli.allow_exec);
        let pretty = serde_json::to_string_pretty(&cfg).expect("Failed to serialize config");
        fs::write(&cli.config, pretty).expect("Failed to write config file");
        println!("Created '{}' with a freshly generated Bearer token.", cli.config.display());
        println!("Run `geminilink --config {}` to start the bridge.", cli.config.display());
        return;
    }

    let mut cfg = match AppConfig::load(&cli.config) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Configuration error: {}", e);
            eprintln!("Tip: Run `geminilink --init <your_workspace_folder>` to generate a config.");
            std::process::exit(1);
        }
    };

    if let Some(mode) = cli.tunnel_mode {
        cfg.tunnel.mode = mode;
    }
    if cli.no_tunnel {
        cfg.tunnel.mode = "none".to_string();
    }

    let bind_addr = cfg.bind_addr.clone();
    let tunnel_cfg = cfg.tunnel.clone();
    let device_name = cfg.device_name.clone();
    let first_secret = cfg.tokens[0].secret.clone();

    let tunnel_state = Arc::new(RwLock::new(TunnelState {
        mode: tunnel_cfg.mode.clone(),
        public_url: tunnel_cfg.public_url.clone(),
        status: "initializing".to_string(),
    }));

    let agent = match AgentStore::open(cfg.agent_event_log_path.clone()) {
        Ok(agent) => agent,
        Err(err) => {
            eprintln!("Failed to load agent event log: {err}");
            std::process::exit(1);
        }
    };

    let state = Arc::new(AppState {
        audit: AuditLogger::new(cfg.audit_log_path.clone()),
        exec: ExecManager::new(),
        agent,
        tunnel: tunnel_state.clone(),
        config: cfg,
    });

    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .expect("Failed to bind local HTTP listener");

    info!("GeminiLink listening on http://{}", bind_addr);
    info!("Local dashboard available at http://{}/_ui", bind_addr);

    spawn_tunnel(
        tunnel_cfg,
        bind_addr,
        tunnel_state,
        device_name,
        first_secret,
    );

    axum::serve(listener, app)
        .await
        .expect("HTTP server terminated unexpectedly");
}

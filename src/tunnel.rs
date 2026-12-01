use crate::config::TunnelConfig;
use regex::Regex;
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::RwLock;
use tokio::time::{sleep, Duration};
use tracing::{info, warn};

#[derive(Debug, Clone, Default)]
pub struct TunnelState {
    pub mode: String,
    pub public_url: Option<String>,
    pub status: String,
}

/// Spawns `cloudflared` in the background if configured (`quick` or `named`),
/// captures the generated `trycloudflare.com` URL, and updates shared state.
pub fn spawn_tunnel(
    cfg: TunnelConfig,
    bind_addr: String,
    shared: Arc<RwLock<TunnelState>>,
    device_name: String,
    first_token_secret: String,
) {
    tokio::spawn(async move {
        match cfg.mode.as_str() {
            "none" => {
                let mut st = shared.write().await;
                st.mode = "none".to_string();
                st.public_url = cfg.public_url.clone();
                st.status = "disabled".to_string();
                return;
            }
            "ssh" | "lhr" | "localhost.run" => {
                let null_cfg = if cfg!(windows) { "NUL" } else { "/dev/null" };
                let forward_spec = format!("80:{}", bind_addr);
                let re = Regex::new(r"https://[a-zA-Z0-9.-]+\.lhr\.life").unwrap();
                let mut attempt: u32 = 0;

                loop {
                    attempt += 1;
                    {
                        let mut st = shared.write().await;
                        st.mode = "ssh".to_string();
                        st.status = if attempt == 1 {
                            "starting".to_string()
                        } else {
                            format!("reconnecting (attempt {})", attempt)
                        };
                    }

                    let mut child = match Command::new("ssh")
                        .args([
                            "-T",
                            "-F",
                            null_cfg,
                            "-o",
                            "StrictHostKeyChecking=no",
                            "-o",
                            "ServerAliveInterval=30",
                            "-o",
                            "ServerAliveCountMax=3",
                            "-o",
                            "ExitOnForwardFailure=yes",
                            "-R",
                            &forward_spec,
                            "nokey@localhost.run",
                        ])
                        .stdout(Stdio::piped())
                        .stderr(Stdio::null())
                        .kill_on_drop(true)
                        .spawn()
                    {
                        Ok(c) => c,
                        Err(e) => {
                            warn!("Could not launch 'ssh' for localhost.run tunnel: {}", e);
                            let mut st = shared.write().await;
                            st.status = format!("ssh_not_found: {}", e);
                            return;
                        }
                    };

                    if let Some(stdout) = child.stdout.take() {
                        let mut reader = BufReader::new(stdout).lines();
                        let mut announced = false;
                        while let Ok(Some(line)) = reader.next_line().await {
                            if !announced {
                                if let Some(m) = re.find(&line) {
                                    let url = m.as_str().to_string();
                                    info!("SSH tunnel (localhost.run) active: {}", url);
                                    {
                                        let mut st = shared.write().await;
                                        st.public_url = Some(url.clone());
                                        st.status = "running".to_string();
                                    }
                                    print_connection_banner(&device_name, &url, &first_token_secret);
                                    announced = true;
                                }
                            }
                        }
                    }

                    let _ = child.wait().await;
                    warn!("SSH tunnel disconnected; reconnecting in 3s...");
                    {
                        let mut st = shared.write().await;
                        st.status = "reconnecting".to_string();
                    }
                    sleep(Duration::from_secs(3)).await;
                }
            }
            "named" => {
                let Some(token) = cfg.named_tunnel_token.clone() else {
                    warn!("Tunnel mode is 'named' but 'named_tunnel_token' is missing");
                    let mut st = shared.write().await;
                    st.mode = "named".to_string();
                    st.status = "misconfigured".to_string();
                    return;
                };
                {
                    let mut st = shared.write().await;
                    st.mode = "named".to_string();
                    st.public_url = cfg.public_url.clone();
                    st.status = "starting".to_string();
                }
                let child = Command::new(&cfg.cloudflared_bin)
                    .args(["tunnel", "run", "--token", &token])
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .kill_on_drop(true)
                    .spawn();

                match child {
                    Ok(mut c) => {
                        {
                            let mut st = shared.write().await;
                            st.status = "running".to_string();
                        }
                        if let Some(url) = &cfg.public_url {
                            print_connection_banner(&device_name, url, &first_token_secret);
                        }
                        let _ = c.wait().await;
                        let mut st = shared.write().await;
                        st.status = "exited".to_string();
                    }
                    Err(e) => {
                        warn!("Failed to launch cloudflared ({}): {}", cfg.cloudflared_bin, e);
                        let mut st = shared.write().await;
                        st.status = format!("error: {}", e);
                    }
                }
            }
            _ => {
                // Default: Cloudflare Quick Tunnel (zero account, zero domain)
                {
                    let mut st = shared.write().await;
                    st.mode = "quick".to_string();
                    st.status = "starting".to_string();
                }
                let local_url = format!("http://{}", bind_addr);
                let mut child = match Command::new(&cfg.cloudflared_bin)
                    .args(["tunnel", "--url", &local_url, "--no-autoupdate"])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .kill_on_drop(true)
                    .spawn()
                {
                    Ok(c) => c,
                    Err(e) => {
                        warn!(
                            "Could not launch '{}' for Quick Tunnel: {}. Install cloudflared or start with --no-tunnel.",
                            cfg.cloudflared_bin, e
                        );
                        let mut st = shared.write().await;
                        st.status = format!("cloudflared_not_found: {}", e);
                        return;
                    }
                };

                let re = Regex::new(r"https://[a-zA-Z0-9-]+\.trycloudflare\.com").unwrap();
                if let Some(stderr) = child.stderr.take() {
                    let mut reader = BufReader::new(stderr).lines();
                    let mut announced = false;
                    while let Ok(Some(line)) = reader.next_line().await {
                        if !announced {
                            if let Some(m) = re.find(&line) {
                                let url = m.as_str().to_string();
                                info!("Cloudflare Quick Tunnel active: {}", url);
                                {
                                    let mut st = shared.write().await;
                                    st.public_url = Some(url.clone());
                                    st.status = "running".to_string();
                                }
                                print_connection_banner(&device_name, &url, &first_token_secret);
                                announced = true;
                            }
                        }
                    }
                }
                let _ = child.wait().await;
                let mut st = shared.write().await;
                st.status = "exited".to_string();
            }
        }
    });
}

fn print_connection_banner(device_name: &str, url: &str, token: &str) {
    println!("\n============================================================");
    println!("  GeminiLink is ONLINE! Paste this into Gemini Task Mode:");
    println!("------------------------------------------------------------");
    println!("  Device: {}", device_name);
    println!("  URL:    {}", url);
    println!("  Token:  {}", token);
    println!("============================================================\n");
}

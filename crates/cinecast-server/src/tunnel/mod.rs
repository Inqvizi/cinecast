use std::process::Stdio;

use regex::Regex;
use serde::Serialize;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    sync::RwLock,
};
use tracing::{info, warn};

use crate::{
    error::AppError,
    process::{hide_console, ProcessRegistry},
};

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum TunnelStatus {
    Stopped,
    Starting,
    Active { url: String },
    Error { message: String },
}

pub struct TunnelManager {
    status: RwLock<TunnelStatus>,
}

impl Default for TunnelManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TunnelManager {
    pub fn new() -> Self {
        Self {
            status: RwLock::new(TunnelStatus::Stopped),
        }
    }

    pub async fn status(&self) -> TunnelStatus {
        let guard = self.status.read().await;
        guard.clone()
    }

    pub async fn start(
        self: &std::sync::Arc<Self>,
        cloudflared_path: &str,
        port: u16,
        processes: &ProcessRegistry,
    ) -> Result<TunnelStatus, AppError> {
        {
            let mut guard = self.status.write().await;
            *guard = TunnelStatus::Starting;
        }

        const MAX_ATTEMPTS: u32 = 3;
        let manager = std::sync::Arc::clone(self);
        let cf_path = cloudflared_path.to_string();
        let procs = processes.clone();

        tokio::spawn(async move {
            let target = format!("http://127.0.0.1:{port}");
            let mut last_err = String::from("cloudflared exited before publishing URL");

            for attempt in 1..=MAX_ATTEMPTS {
                // Respect manual stop between retries.
                if !matches!(*manager.status.read().await, TunnelStatus::Starting) {
                    return;
                }

                let mut cmd = Command::new(&cf_path);
                hide_console(&mut cmd);
                let spawned = cmd
                    .args([
                        "tunnel",
                        "--url",
                        &target,
                        "--protocol",
                        "http2",
                        "--no-autoupdate",
                    ])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .kill_on_drop(true)
                    .spawn();

                let mut child = match spawned {
                    Ok(c) => c,
                    Err(err) => {
                        let mut guard = manager.status.write().await;
                        *guard = TunnelStatus::Error {
                            message: format!("failed to start cloudflared: {err}"),
                        };
                        return;
                    }
                };

                let stderr = child.stderr.take();
                procs.register("cloudflared".into(), child).await;

                let mut found = false;
                let mut attempt_err: Option<String> = None;

                if let Some(stderr_pipe) = stderr {
                    let mut lines = BufReader::new(stderr_pipe).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        if !found {
                            if let Some(url) = extract_tunnel_url(&line) {
                                info!(url = %url, attempt, "cloudflared quick tunnel active");
                                let mut guard = manager.status.write().await;
                                *guard = TunnelStatus::Active { url };
                                found = true;
                            } else if line.contains("ERR ") || line.contains("failed to ") {
                                attempt_err = Some(line);
                            }
                        }
                        // Keep draining stderr until EOF so cloudflared doesn't hit BrokenPipe.
                    }
                }

                if found {
                    return;
                }

                if let Some(err_line) = attempt_err {
                    last_err = err_line;
                }

                let is_retryable = last_err.contains("deadline exceeded")
                    || last_err.contains("Timeout")
                    || last_err.contains("timeout")
                    || last_err.contains("connection reset");

                if attempt < MAX_ATTEMPTS && is_retryable {
                    warn!(attempt, error = %last_err, "cloudflared timed out, retrying...");
                    procs.kill_by_key("cloudflared").await;
                    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                    continue;
                }
                break;
            }

            let mut guard = manager.status.write().await;
            if matches!(*guard, TunnelStatus::Starting) {
                warn!(error = %last_err, "cloudflared exited before publishing a trycloudflare URL");
                *guard = TunnelStatus::Error { message: last_err };
            }
        });

        Ok(self.status().await)
    }

    pub async fn stop(&self, processes: &ProcessRegistry) -> TunnelStatus {
        processes.kill_by_key("cloudflared").await;
        let mut guard = self.status.write().await;
        *guard = TunnelStatus::Stopped;
        guard.clone()
    }
}

pub fn extract_tunnel_url(line: &str) -> Option<String> {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"https://([a-zA-Z0-9-]+)\.trycloudflare\.com")
            .unwrap_or_else(|_| unreachable!("static regex is valid"))
    });
    for caps in re.captures_iter(line) {
        let sub = caps.get(1)?.as_str().to_ascii_lowercase();
        if matches!(sub.as_str(), "api" | "www" | "update" | "status") {
            continue;
        }
        return Some(caps.get(0)?.as_str().to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_trycloudflare_url_from_log_line() {
        let log = "2026-12-20T18:00:00Z INF |  https://amber-cinema-42.trycloudflare.com  |";
        assert_eq!(
            extract_tunnel_url(log).as_deref(),
            Some("https://amber-cinema-42.trycloudflare.com")
        );
        assert_eq!(
            extract_tunnel_url(
                "2026-12-22T00:49:00Z ERR failed to request quick Tunnel: Post \"https://api.trycloudflare.com/tunnel\": context deadline exceeded"
            ),
            None
        );
        assert_eq!(extract_tunnel_url("no url here"), None);
    }
}

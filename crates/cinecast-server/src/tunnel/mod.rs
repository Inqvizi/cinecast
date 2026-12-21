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

        let target = format!("http://127.0.0.1:{port}");
        let mut cmd = Command::new(cloudflared_path);
        hide_console(&mut cmd);
        let mut child = cmd
            .args(["tunnel", "--url", &target, "--no-autoupdate"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| AppError::Internal(format!("failed to start cloudflared: {err}")))?;

        let stderr = child.stderr.take();
        processes.register("cloudflared".into(), child).await;

        if let Some(stderr_pipe) = stderr {
            let manager = std::sync::Arc::clone(self);
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr_pipe).lines();
                let mut found = false;
                while let Ok(Some(line)) = lines.next_line().await {
                    if !found {
                        if let Some(url) = extract_tunnel_url(&line) {
                            info!(url = %url, "cloudflared quick tunnel active");
                            let mut guard = manager.status.write().await;
                            *guard = TunnelStatus::Active { url };
                            found = true;
                        }
                    }
                    // Keep draining stderr until EOF so cloudflared doesn't hit BrokenPipe.
                }
                if !found {
                    let mut guard = manager.status.write().await;
                    if matches!(*guard, TunnelStatus::Starting) {
                        warn!("cloudflared exited before publishing a trycloudflare URL");
                        *guard = TunnelStatus::Error {
                            message: "cloudflared exited before publishing URL".into(),
                        };
                    }
                }
            });
        }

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
    let re = Regex::new(r"https://[a-zA-Z0-9-]+\.trycloudflare\.com").ok()?;
    re.find(line).map(|m| m.as_str().to_string())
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
        assert_eq!(extract_tunnel_url("no url here"), None);
    }
}

pub mod config;
pub mod error;
pub mod media;
pub mod process;
pub mod server;
pub mod state;
pub mod tunnel;

use std::path::PathBuf;

use tracing::{error, info};

use crate::{server::build_router, state::AppState};

pub fn discover_lan_urls(port: u16, room_key: &str) -> Vec<String> {
    let mut urls = Vec::new();
    if let Ok(socket) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("8.8.8.8:80").is_ok() {
            if let Ok(local_addr) = socket.local_addr() {
                urls.push(format!("http://{}:{port}/?key={room_key}", local_addr.ip()));
            }
        }
    }
    urls.push(format!("http://127.0.0.1:{port}/?key={room_key}"));
    urls
}

pub fn resolve_frontend_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let bundled = dir.join("dist");
            if bundled.is_dir() {
                return bundled;
            }
        }
    }

    for candidate in [
        "dist",
        "../dist",
        "../../dist",
        "../../../dist",
        "../../../../dist",
    ] {
        let p = PathBuf::from(candidate);
        if p.join("index.html").is_file() {
            return p;
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent();
        for _ in 0..5 {
            if let Some(d) = dir {
                let candidate = d.join("dist");
                if candidate.join("index.html").is_file() {
                    return candidate;
                }
                dir = d.parent();
            } else {
                break;
            }
        }
    }

    PathBuf::from("dist")
}

/// Binds the embedded Axum + Tokio server and serves until `state.cancel` is triggered.
pub async fn run_embedded_server(state: AppState) {
    let preferred = state.config.preferred_port;
    let bind_addr = format!("0.0.0.0:{preferred}");

    let listener = match tokio::net::TcpListener::bind(&bind_addr).await {
        Ok(l) => l,
        Err(err) => {
            error!(addr = %bind_addr, error = %err, "preferred port unavailable, binding ephemeral port");
            match tokio::net::TcpListener::bind("0.0.0.0:0").await {
                Ok(l) => l,
                Err(fallback_err) => {
                    error!(error = %fallback_err, "failed to bind embedded Axum server");
                    return;
                }
            }
        }
    };

    if let Ok(local_addr) = listener.local_addr() {
        state.set_bound_port(local_addr.port());
        info!(
            port = local_addr.port(),
            "CineCast embedded Axum server listening"
        );
    }

    let cancel = state.cancel.clone();
    let router = build_router(state);

    if let Err(err) = axum::serve(listener, router)
        .with_graceful_shutdown(cancel.cancelled_owned())
        .await
    {
        error!(error = %err, "embedded Axum server exited with error");
    }
}

/// Cancels background tasks, terminates tracked child processes, and removes temp HLS files.
pub async fn shutdown_and_cleanup(state: &AppState) {
    state.cancel.cancel();
    let _ = state.tunnel.stop(&state.processes).await;
    state.processes.kill_all().await;
    let _ = tokio::fs::remove_dir_all(&state.config.temp_dir).await;
}

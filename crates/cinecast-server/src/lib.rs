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

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NetworkLink {
    pub label: String,
    pub ip: String,
    pub url: String,
    pub is_mesh: bool,
}

/// Classifies an IPv4 address + optional Windows adapter name into a friendly network label.
/// Returns `None` for loopback, link-local, or internal virtual switch adapters (WSL/Hyper-V/Docker).
pub fn classify_ipv4(adapter_name: &str, ip: std::net::Ipv4Addr) -> Option<(&'static str, bool)> {
    if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
        return None;
    }
    let name = adapter_name.to_ascii_lowercase();
    if name.contains("vethernet")
        || name.contains("docker")
        || name.contains("wsl")
        || name.contains("virtualbox")
        || name.contains("vmware")
    {
        return None;
    }

    let o = ip.octets();
    if name.contains("tailscale") || (o[0] == 100 && (64..=127).contains(&o[1])) {
        return Some(("Tailscale", true));
    }
    if name.contains("radmin") || o[0] == 26 {
        return Some(("Radmin VPN", true));
    }
    if name.contains("hamachi") || o[0] == 25 {
        return Some(("Hamachi", true));
    }
    if name.contains("zerotier") {
        return Some(("ZeroTier", true));
    }
    if name.contains("wireguard") || name.contains("wintun") {
        return Some(("WireGuard", true));
    }
    if ip.is_private() {
        return Some(("LAN", false));
    }
    None
}

/// Discovers direct LAN, mesh VPN (Tailscale, Radmin VPN, Hamachi, ZeroTier, WireGuard),
/// and Porthole (Steam local port forwarding on TCP `port`) links.
pub fn discover_network_links(port: u16, room_key: &str) -> Vec<NetworkLink> {
    let mut found: Vec<NetworkLink> = Vec::new();
    let mut seen_ips = std::collections::HashSet::new();

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(out) = std::process::Command::new("ipconfig.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut current_adapter = String::new();
            for raw_line in text.lines() {
                let line = raw_line.trim_end();
                if !line.starts_with(' ') && line.ends_with(':') && !line.trim().is_empty() {
                    current_adapter = line.trim().trim_end_matches(':').to_string();
                    continue;
                }
                if !raw_line.contains("IPv4") {
                    continue;
                }
                if let Some(ip_str) = raw_line.split(':').nth(1) {
                    let clean = ip_str
                        .trim()
                        .trim_end_matches("(Preferred)")
                        .trim_end_matches("(Основной)")
                        .trim_end_matches("(Основна)")
                        .trim();
                    if let Ok(ip) = clean.parse::<std::net::Ipv4Addr>() {
                        if let Some((label, is_mesh)) = classify_ipv4(&current_adapter, ip) {
                            let ip_s = ip.to_string();
                            if seen_ips.insert(ip_s.clone()) {
                                found.push(NetworkLink {
                                    label: label.to_string(),
                                    url: format!("http://{ip_s}:{port}/?key={room_key}"),
                                    ip: ip_s,
                                    is_mesh,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    // Fallback default route IP if not already present.
    if let Ok(socket) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("8.8.8.8:80").is_ok() {
            if let Ok(local_addr) = socket.local_addr() {
                if let std::net::IpAddr::V4(ip) = local_addr.ip() {
                    let ip_s = ip.to_string();
                    if seen_ips.insert(ip_s.clone()) {
                        let (label, is_mesh) = classify_ipv4("", ip).unwrap_or(("LAN", false));
                        found.push(NetworkLink {
                            label: label.to_string(),
                            url: format!("http://{ip_s}:{port}/?key={room_key}"),
                            ip: ip_s,
                            is_mesh,
                        });
                    }
                }
            }
        }
    }

    // Put mesh/VPN links first, then LAN.
    found.sort_by_key(|l| !l.is_mesh);

    // Porthole (Steam Local Port Sharing) proxies the local TCP port straight to friends' 127.0.0.1.
    found.push(NetworkLink {
        label: format!("Porthole · TCP {port}"),
        ip: format!("127.0.0.1:{port}"),
        url: format!("http://127.0.0.1:{port}/?key={room_key}"),
        is_mesh: false,
    });

    found
}

pub fn discover_lan_urls(port: u16, room_key: &str) -> Vec<String> {
    let mut urls: Vec<String> = discover_network_links(port, room_key)
        .into_iter()
        .map(|l| l.url)
        .collect();
    if urls.is_empty() {
        urls.push(format!("http://127.0.0.1:{port}/?key={room_key}"));
    }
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

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    #[test]
    fn classifies_mesh_vpn_and_lan_ips() {
        assert_eq!(
            classify_ipv4("Tailscale", Ipv4Addr::new(100, 84, 12, 34)),
            Some(("Tailscale", true))
        );
        assert_eq!(
            classify_ipv4("Ethernet", Ipv4Addr::new(100, 100, 1, 2)),
            Some(("Tailscale", true))
        );
        assert_eq!(
            classify_ipv4("Radmin VPN", Ipv4Addr::new(26, 12, 34, 56)),
            Some(("Radmin VPN", true))
        );
        assert_eq!(
            classify_ipv4("Hamachi", Ipv4Addr::new(25, 1, 2, 3)),
            Some(("Hamachi", true))
        );
        assert_eq!(
            classify_ipv4("ZeroTier One [abc]", Ipv4Addr::new(10, 147, 17, 5)),
            Some(("ZeroTier", true))
        );
        assert_eq!(
            classify_ipv4("Ethernet", Ipv4Addr::new(192, 168, 0, 138)),
            Some(("LAN", false))
        );
        assert_eq!(
            classify_ipv4("vEthernet (WSL)", Ipv4Addr::new(172, 20, 0, 1)),
            None
        );
        assert_eq!(
            classify_ipv4("Loopback", Ipv4Addr::new(127, 0, 0, 1)),
            None
        );
    }
}

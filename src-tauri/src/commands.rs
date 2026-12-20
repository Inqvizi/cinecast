use serde::Serialize;
use tauri::State;

use crate::state::AppState;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostBootstrap {
    pub server_port: u16,
    pub host_token: String,
    pub room_key: String,
    pub room_pin: String,
    pub lan_urls: Vec<String>,
}

#[tauri::command]
pub fn get_host_bootstrap(state: State<'_, AppState>) -> HostBootstrap {
    let port = state.port();
    HostBootstrap {
        server_port: port,
        host_token: state.config.host_token.clone(),
        room_key: state.config.room_key.clone(),
        room_pin: state.config.room_pin.clone(),
        lan_urls: discover_lan_urls(port, &state.config.room_key),
    }
}

fn discover_lan_urls(port: u16, room_key: &str) -> Vec<String> {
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

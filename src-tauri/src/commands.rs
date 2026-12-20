use std::path::PathBuf;

use serde::Serialize;
use tauri::State;
use tauri_plugin_dialog::DialogExt;

use crate::{
    media::{MediaInfo, SubtitleTrackInfo},
    state::AppState,
    tunnel::TunnelStatus,
};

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

#[tauri::command]
pub async fn pick_media_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().add_filter("Video", &["mkv", "mp4", "mov", "webm"]).pick_file(move |p| {
        let _ = tx.send(p.map(|f| f.to_string()));
    });
    rx.await.map_err(|_| "dialog cancelled".to_string())
}

#[tauri::command]
pub async fn load_media_path(
    state: State<'_, AppState>,
    path: String,
) -> Result<MediaInfo, String> {
    let ffmpeg = state
        .config
        .binaries
        .ffmpeg
        .as_deref()
        .ok_or_else(|| "ffmpeg not found on PATH".to_string())?;
    let ffprobe = state
        .config
        .binaries
        .ffprobe
        .as_deref()
        .ok_or_else(|| "ffprobe not found on PATH".to_string())?;

    let next_rev = state.room.snapshot().await.media_revision.saturating_add(1);
    let info = state
        .media
        .load_file(
            ffmpeg,
            ffprobe,
            &state.config.temp_dir,
            &state.processes,
            PathBuf::from(path),
            next_rev,
        )
        .await
        .map_err(|e| e.to_string())?;

    state.room.set_media_loaded(info.file_name.clone()).await;
    Ok(info)
}

#[tauri::command]
pub async fn upload_local_subtitle(
    state: State<'_, AppState>,
    path: String,
) -> Result<SubtitleTrackInfo, String> {
    let pb = PathBuf::from(&path);
    let raw = tokio::fs::read_to_string(&pb).await.map_err(|e| e.to_string())?;
    let is_vtt = path.to_lowercase().ends_with(".vtt");
    let title = pb
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Subtitle".to_string());

    state.media.add_external_subtitle(title, &raw, is_vtt).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_tunnel_status(state: State<'_, AppState>) -> Result<TunnelStatus, String> {
    Ok(state.tunnel.status().await)
}

#[tauri::command]
pub async fn start_tunnel(state: State<'_, AppState>) -> Result<TunnelStatus, String> {
    let cf = state
        .config
        .binaries
        .cloudflared
        .as_deref()
        .ok_or_else(|| "cloudflared not found on PATH".to_string())?;
    state.tunnel.start(cf, state.port(), &state.processes).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stop_tunnel(state: State<'_, AppState>) -> Result<TunnelStatus, String> {
    Ok(state.tunnel.stop(&state.processes).await)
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

use std::{path::PathBuf, sync::mpsc as std_mpsc};

use cinecast_server::{
    config::ServerConfig,
    discover_lan_urls,
    media::{probe::MediaInfo, ScreenStartOptions, ScreenStreamStatus},
    resolve_frontend_dir, run_embedded_server,
    server::auth::AuthRole,
    shutdown_and_cleanup,
    state::AppState,
    tunnel::TunnelStatus,
};
use tokio::sync::mpsc as tokio_mpsc;

use crate::core::protocol::RoomMode;

#[derive(Debug, Clone)]
pub struct HostInfo {
    pub port: u16,
    pub host_token: String,
    pub room_key: String,
    pub room_pin: String,
    pub lan_urls: Vec<String>,
}

impl HostInfo {
    pub fn primary_lan_url(&self) -> String {
        self.lan_urls
            .first()
            .cloned()
            .unwrap_or_else(|| format!("http://127.0.0.1:{}/?key={}", self.port, self.room_key))
    }

    pub fn local_ws_url(&self) -> String {
        format!("ws://127.0.0.1:{}/ws", self.port)
    }
}

#[derive(Debug)]
pub enum HostCommand {
    LoadMedia { path: PathBuf },
    StartTunnel,
    StopTunnel,
    StartScreen {
        height: u32,
        fps: u32,
        bitrate_mbps: u32,
        source: String,
    },
    StopScreen,
    SetHostOnly(bool),
    SetMode(RoomMode),
    Shutdown,
}

#[derive(Debug)]
pub enum HostEvent {
    Started(HostInfo),
    MediaLoaded {
        #[allow(dead_code)]
        file_name: String,
        duration: f64,
        video_codec: String,
        audio_tracks: usize,
        sub_tracks: usize,
    },
    Tunnel(TunnelStatus),
    Screen(ScreenStreamStatus),
    Error(String),
    Stopped,
}

pub struct HostController {
    cmd_tx: tokio_mpsc::UnboundedSender<HostCommand>,
}

impl HostController {
    pub fn start() -> (Self, std_mpsc::Receiver<HostEvent>) {
        let (cmd_tx, mut cmd_rx) = tokio_mpsc::unbounded_channel::<HostCommand>();
        let (ev_tx, ev_rx) = std_mpsc::channel::<HostEvent>();

        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Runtime::new() else {
                let _ = ev_tx.send(HostEvent::Error("failed to create tokio runtime".into()));
                return;
            };

            rt.block_on(async move {
                let config = ServerConfig::new_default();
                let frontend_dir = resolve_frontend_dir();
                let state = AppState::new(config, frontend_dir);

                let server_state = state.clone();
                let server_task = tokio::spawn(run_embedded_server(server_state));

                // Wait briefly for the TcpListener to bind and publish its port.
                tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                let port = state.port();
                let info = HostInfo {
                    port,
                    host_token: state.config.host_token.clone(),
                    room_key: state.config.room_key.clone(),
                    room_pin: state.config.room_pin.clone(),
                    lan_urls: discover_lan_urls(port, &state.config.room_key),
                };
                let _ = ev_tx.send(HostEvent::Started(info));

                let mut tunnel_poll = tokio::time::interval(std::time::Duration::from_millis(500));
                tunnel_poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                let mut last_tunnel_sig = format!("{:?}", state.tunnel.status().await);

                loop {
                    tokio::select! {
                        _ = tunnel_poll.tick() => {
                            let status = state.tunnel.status().await;
                            let sig = format!("{status:?}");
                            if sig != last_tunnel_sig {
                                last_tunnel_sig = sig;
                                let _ = ev_tx.send(HostEvent::Tunnel(status));
                            }
                        }
                        maybe_cmd = cmd_rx.recv() => {
                            let Some(cmd) = maybe_cmd else {
                                break;
                            };
                            match cmd {
                                HostCommand::LoadMedia { path } => {
                                    let Some(ffprobe) = state.config.binaries.ffprobe.as_deref() else {
                                        let _ = ev_tx.send(HostEvent::Error(
                                            "ffprobe not found on PATH (set CINECAST_FFPROBE)".into(),
                                        ));
                                        continue;
                                    };
                                    let next_rev =
                                        state.room.snapshot().await.media_revision.saturating_add(1);
                                    match state
                                        .media
                                        .load_file(
                                            ffprobe,
                                            &state.config.temp_dir,
                                            &state.processes,
                                            path,
                                            next_rev,
                                        )
                                        .await
                                    {
                                        Ok(MediaInfo {
                                            file_name,
                                            duration,
                                            video,
                                            audio_tracks,
                                            subtitles,
                                            ..
                                        }) => {
                                            state.room.set_media_loaded(file_name.clone()).await;
                                            let _ = ev_tx.send(HostEvent::MediaLoaded {
                                                file_name,
                                                duration,
                                                video_codec: video.codec.to_uppercase(),
                                                audio_tracks: audio_tracks.len(),
                                                sub_tracks: subtitles.len(),
                                            });
                                        }
                                        Err(err) => {
                                            let _ = ev_tx.send(HostEvent::Error(err.to_string()));
                                        }
                                    }
                                }
                                HostCommand::StartTunnel => {
                                    let Some(cf) = state.config.binaries.cloudflared.as_deref() else {
                                        let status = TunnelStatus::Error {
                                            message: "cloudflared not found on PATH (set CINECAST_CLOUDFLARED)".into(),
                                        };
                                        last_tunnel_sig = format!("{status:?}");
                                        let _ = ev_tx.send(HostEvent::Tunnel(status));
                                        continue;
                                    };
                                    let _ = ev_tx.send(HostEvent::Tunnel(TunnelStatus::Starting));
                                    match state.tunnel.start(cf, state.port(), &state.processes).await {
                                        Ok(status) => {
                                            last_tunnel_sig = format!("{status:?}");
                                            let _ = ev_tx.send(HostEvent::Tunnel(status));
                                        }
                                        Err(err) => {
                                            let status = TunnelStatus::Error {
                                                message: err.to_string(),
                                            };
                                            last_tunnel_sig = format!("{status:?}");
                                            let _ = ev_tx.send(HostEvent::Tunnel(status));
                                        }
                                    }
                                }
                                HostCommand::StopTunnel => {
                                    let status = state.tunnel.stop(&state.processes).await;
                                    last_tunnel_sig = format!("{status:?}");
                                    let _ = ev_tx.send(HostEvent::Tunnel(status));
                                }
                                HostCommand::StartScreen {
                                    height,
                                    fps,
                                    bitrate_mbps,
                                    source,
                                } => {
                                    let Some(ffmpeg) = state.config.binaries.ffmpeg.as_deref() else {
                                        let _ = ev_tx.send(HostEvent::Error("ffmpeg not found on PATH".into()));
                                        continue;
                                    };
                                    match state
                                        .screen
                                        .start(
                                            ffmpeg,
                                            &state.processes,
                                            ScreenStartOptions {
                                                height,
                                                fps,
                                                bitrate_mbps,
                                                source,
                                            },
                                        )
                                        .await
                                    {
                                        Ok(status) => {
                                            let _ = ev_tx.send(HostEvent::Screen(status));
                                        }
                                        Err(err) => {
                                            let _ = ev_tx.send(HostEvent::Error(err.to_string()));
                                        }
                                    }
                                }
                                HostCommand::StopScreen => {
                                    let status = state.screen.stop(&state.processes).await;
                                    let _ = ev_tx.send(HostEvent::Screen(status));
                                }
                                HostCommand::SetHostOnly(host_only) => {
                                    let _ = state.room.set_host_only(AuthRole::Host, host_only).await;
                                }
                                HostCommand::SetMode(mode) => {
                                    if mode == RoomMode::Cinema && state.screen.status().await.active {
                                        let stopped = state.screen.stop(&state.processes).await;
                                        let _ = ev_tx.send(HostEvent::Screen(stopped));
                                    }
                                    let server_mode = match mode {
                                        RoomMode::Cinema => cinecast_server::server::room::RoomMode::Cinema,
                                        RoomMode::Screen => cinecast_server::server::room::RoomMode::Screen,
                                    };
                                    let _ = state.room.set_mode(AuthRole::Host, server_mode).await;
                                }
                                HostCommand::Shutdown => {
                                    break;
                                }
                            }
                        }
                    }
                }

                shutdown_and_cleanup(&state).await;
                server_task.abort();
                let _ = ev_tx.send(HostEvent::Stopped);
            });
        });

        (Self { cmd_tx }, ev_rx)
    }

    pub fn send(&self, cmd: HostCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn shutdown(&self) {
        let _ = self.cmd_tx.send(HostCommand::Shutdown);
    }
}

impl Drop for HostController {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Enumerates visible top-level window titles for native Screen Share window selection.
#[cfg(windows)]
pub fn list_open_windows() -> Vec<String> {
    use windows_sys::Win32::{
        Foundation::{BOOL, HWND, LPARAM},
        UI::WindowsAndMessaging::{EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible},
    };

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return 1;
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 1);
        if copied > 0 {
            let title = String::from_utf16_lossy(&buf[..copied as usize]).trim().to_string();
            if !title.is_empty()
                && title != "Program Manager"
                && title != "Windows Input Experience"
                && title != "Settings"
            {
                let out = &mut *(lparam as *mut Vec<String>);
                if !out.contains(&title) {
                    out.push(title);
                }
            }
        }
        1
    }

    let mut titles: Vec<String> = Vec::new();
    unsafe {
        EnumWindows(Some(enum_cb), &mut titles as *mut Vec<String> as LPARAM);
    }
    titles.sort();
    titles.truncate(20);
    titles
}

#[cfg(not(windows))]
pub fn list_open_windows() -> Vec<String> {
    Vec::new()
}

use std::{sync::mpsc as std_mpsc, time::Duration};

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc as tokio_mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message};

use crate::core::protocol::{now_ms, AuthRole, Participant, PlaybackAction, RoomState, SyncStatus};

#[derive(Debug)]
pub enum WsCommand {
    PlaybackControl {
        action: PlaybackAction,
        media_time: f64,
    },
    Telemetry {
        ping_ms: Option<u32>,
        drift_ms: Option<i32>,
        sync_status: SyncStatus,
    },
}

#[derive(Debug)]
pub enum WsEvent {
    Connected,
    Disconnected(String),
    Welcome {
        peer_id: String,
        role: AuthRole,
        stream_token: String,
        state: RoomState,
        participants: Vec<Participant>,
    },
    RoomState(RoomState),
    Participants(Vec<Participant>),
    Pong {
        client_send_ms: u64,
        server_time_ms: u64,
        client_recv_ms: u64,
    },
    Error(String),
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ServerMsg {
    Welcome {
        #[serde(rename = "peerId")]
        peer_id: String,
        role: AuthRole,
        #[serde(rename = "streamToken")]
        stream_token: String,
        state: RoomState,
        #[serde(default)]
        participants: Vec<Participant>,
    },
    RoomState {
        state: RoomState,
    },
    Participants {
        participants: Vec<Participant>,
    },
    Pong {
        #[serde(rename = "clientTimeMs")]
        client_time_ms: u64,
        #[serde(rename = "serverTimeMs", default)]
        server_time_ms: u64,
    },
    Error {
        message: String,
    },
    #[serde(other)]
    Other,
}

pub struct WsWorker {
    cmd_tx: tokio_mpsc::UnboundedSender<WsCommand>,
}

impl WsWorker {
    pub fn spawn(
        ws_url: String,
        key: Option<String>,
        pin: Option<String>,
        host_token: Option<String>,
        display_name: String,
    ) -> (Self, std_mpsc::Receiver<WsEvent>) {
        let (cmd_tx, mut cmd_rx) = tokio_mpsc::unbounded_channel::<WsCommand>();
        let (ev_tx, ev_rx) = std_mpsc::channel::<WsEvent>();

        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Runtime::new() else {
                let _ = ev_tx.send(WsEvent::Error("failed to create tokio runtime".into()));
                return;
            };
            rt.block_on(async move {
                let conn = match connect_async(&ws_url).await {
                    Ok((ws, _)) => ws,
                    Err(e) => {
                        let _ = ev_tx.send(WsEvent::Disconnected(e.to_string()));
                        return;
                    }
                };
                let _ = ev_tx.send(WsEvent::Connected);

                let (mut sink, mut stream) = conn.split();
                let auth = json!({
                    "type": "auth",
                    "key": key,
                    "pin": pin,
                    "hostToken": host_token,
                    "displayName": display_name,
                });
                let _ = sink.send(Message::Text(auth.to_string().into())).await;

                // Initial 3-ping NTP burst (lowest RTT sample wins).
                for _ in 0..3 {
                    let ping = json!({ "type": "ping", "clientTimeMs": now_ms() });
                    let _ = sink.send(Message::Text(ping.to_string().into())).await;
                    tokio::time::sleep(Duration::from_millis(60)).await;
                }

                let mut ping_interval = tokio::time::interval(Duration::from_secs(30));
                ping_interval.tick().await;

                loop {
                    tokio::select! {
                        _ = ping_interval.tick() => {
                            let ping = json!({ "type": "ping", "clientTimeMs": now_ms() });
                            if sink.send(Message::Text(ping.to_string().into())).await.is_err() {
                                break;
                            }
                        }
                        Some(cmd) = cmd_rx.recv() => {
                            let payload = match cmd {
                                WsCommand::PlaybackControl { action, media_time } => json!({
                                    "type": "playback_control",
                                    "action": action,
                                    "mediaTime": media_time,
                                }),
                                WsCommand::Telemetry { ping_ms, drift_ms, sync_status } => json!({
                                    "type": "client_telemetry",
                                    "pingMs": ping_ms,
                                    "driftMs": drift_ms,
                                    "syncStatus": sync_status,
                                }),
                            };
                            if sink.send(Message::Text(payload.to_string().into())).await.is_err() {
                                break;
                            }
                        }
                        frame = stream.next() => {
                            match frame {
                                Some(Ok(Message::Text(text))) => {
                                    if let Ok(msg) = serde_json::from_str::<ServerMsg>(&text) {
                                        match msg {
                                            ServerMsg::Welcome {
                                                peer_id,
                                                role,
                                                stream_token,
                                                state,
                                                participants,
                                            } => {
                                                let _ = ev_tx.send(WsEvent::Welcome {
                                                    peer_id,
                                                    role,
                                                    stream_token,
                                                    state,
                                                    participants,
                                                });
                                            }
                                            ServerMsg::RoomState { state } => {
                                                let _ = ev_tx.send(WsEvent::RoomState(state));
                                            }
                                            ServerMsg::Participants { participants } => {
                                                let _ = ev_tx.send(WsEvent::Participants(participants));
                                            }
                                            ServerMsg::Pong {
                                                client_time_ms,
                                                server_time_ms,
                                            } => {
                                                let _ = ev_tx.send(WsEvent::Pong {
                                                    client_send_ms: client_time_ms,
                                                    server_time_ms: if server_time_ms == 0 {
                                                        now_ms()
                                                    } else {
                                                        server_time_ms
                                                    },
                                                    client_recv_ms: now_ms(),
                                                });
                                            }
                                            ServerMsg::Error { message } => {
                                                let _ = ev_tx.send(WsEvent::Error(message));
                                            }
                                            ServerMsg::Other => {}
                                        }
                                    }
                                }
                                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                                _ => {}
                            }
                        }
                    }
                }
                let _ = ev_tx.send(WsEvent::Disconnected("connection closed".into()));
            });
        });

        (Self { cmd_tx }, ev_rx)
    }

    pub fn send(&self, cmd: WsCommand) {
        let _ = self.cmd_tx.send(cmd);
    }
}

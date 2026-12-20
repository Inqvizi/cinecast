use std::sync::mpsc as std_mpsc;

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc as tokio_mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message};

use crate::protocol::{now_ms, PlaybackAction, RoomState};

#[derive(Debug)]
pub enum WsCommand {
    PlaybackControl {
        action: PlaybackAction,
        media_time: f64,
    },
}

#[derive(Debug)]
pub enum WsEvent {
    Connected,
    Disconnected(String),
    Welcome {
        stream_token: String,
        state: RoomState,
    },
    RoomState(RoomState),
    Pong {
        ping_ms: u32,
    },
    Error(String),
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ServerMsg {
    Welcome {
        #[serde(rename = "streamToken")]
        stream_token: String,
        state: RoomState,
    },
    RoomState {
        state: RoomState,
    },
    Pong {
        #[serde(rename = "clientTimeMs")]
        client_time_ms: u64,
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
                    "displayName": display_name,
                });
                let _ = sink.send(Message::Text(auth.to_string().into())).await;
                let ping = json!({ "type": "ping", "clientTimeMs": now_ms() });
                let _ = sink.send(Message::Text(ping.to_string().into())).await;

                loop {
                    tokio::select! {
                        Some(cmd) = cmd_rx.recv() => {
                            let WsCommand::PlaybackControl { action, media_time } = cmd;
                            let payload = json!({
                                "type": "playback_control",
                                "action": action,
                                "mediaTime": media_time,
                            });
                            if sink.send(Message::Text(payload.to_string().into())).await.is_err() {
                                break;
                            }
                        }
                        frame = stream.next() => {
                            match frame {
                                Some(Ok(Message::Text(text))) => {
                                    if let Ok(msg) = serde_json::from_str::<ServerMsg>(&text) {
                                        match msg {
                                            ServerMsg::Welcome { stream_token, state } => {
                                                let _ = ev_tx.send(WsEvent::Welcome { stream_token, state });
                                            }
                                            ServerMsg::RoomState { state } => {
                                                let _ = ev_tx.send(WsEvent::RoomState(state));
                                            }
                                            ServerMsg::Pong { client_time_ms } => {
                                                let rtt = now_ms().saturating_sub(client_time_ms) as u32;
                                                let _ = ev_tx.send(WsEvent::Pong { ping_ms: rtt });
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

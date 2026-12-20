use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::sync::mpsc;
use tracing::debug;
use uuid::Uuid;

use crate::{
    server::{
        auth::{verify_access, AuthRole},
        room::{now_ms, Participant, PlaybackAction, RoomMode, ServerMessage, SyncStatus},
    },
    state::AppState,
};

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientMessage {
    Auth {
        key: Option<String>,
        pin: Option<String>,
        #[serde(rename = "hostToken")]
        host_token: Option<String>,
        #[serde(rename = "displayName")]
        display_name: Option<String>,
    },
    Ping {
        #[serde(rename = "clientTimeMs")]
        client_time_ms: u64,
    },
    PlaybackControl {
        action: PlaybackAction,
        #[serde(rename = "mediaTime")]
        media_time: Option<f64>,
    },
    SetMode {
        mode: RoomMode,
    },
    SetHostOnly {
        #[serde(rename = "hostOnly")]
        host_only: bool,
    },
    ClientTelemetry {
        #[serde(rename = "pingMs")]
        ping_ms: Option<u32>,
        #[serde(rename = "driftMs")]
        drift_ms: Option<i32>,
        #[serde(rename = "syncStatus")]
        sync_status: SyncStatus,
    },
    WebrtcStreamState {
        active: bool,
    },
    WebrtcJoinStream {
        #[serde(rename = "targetPeerId")]
        target_peer_id: String,
    },
    WebrtcOffer {
        #[serde(rename = "targetPeerId")]
        target_peer_id: String,
        sdp: serde_json::Value,
    },
    WebrtcAnswer {
        #[serde(rename = "targetPeerId")]
        target_peer_id: String,
        sdp: serde_json::Value,
    },
    WebrtcIce {
        #[serde(rename = "targetPeerId")]
        target_peer_id: String,
        candidate: serde_json::Value,
    },
}

pub async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (direct_tx, mut direct_rx) = mpsc::unbounded_channel::<String>();
    let mut broadcast_rx = state.room.subscribe();

    let peer_id = Uuid::new_v4().simple().to_string();
    let mut authed_role: Option<AuthRole> = None;

    let writer_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                Some(msg) = direct_rx.recv() => {
                    if ws_tx.send(Message::Text(msg.into())).await.is_err() {
                        break;
                    }
                }
                res = broadcast_rx.recv() => {
                    match res {
                        Ok(msg) => {
                            if ws_tx.send(Message::Text(msg.into())).await.is_err() {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
                else => break,
            }
        }
    });

    while let Some(frame) = ws_rx.next().await {
        let text = match frame {
            Ok(Message::Text(t)) => t,
            Ok(Message::Close(_)) => break,
            Ok(_) => continue,
            Err(_) => break,
        };

        let Ok(parsed) = serde_json::from_str::<ClientMessage>(&text) else {
            send_direct(
                &direct_tx,
                &ServerMessage::Error {
                    code: "bad_message",
                    message: "invalid websocket payload".into(),
                },
            );
            continue;
        };

        match parsed {
            ClientMessage::Auth {
                key,
                pin,
                host_token,
                display_name,
            } => {
                match verify_access(
                    &state.config,
                    key.as_deref(),
                    pin.as_deref(),
                    host_token.as_deref(),
                ) {
                    Ok(role) => {
                        let name = sanitize_name(display_name.as_deref(), role);
                        let participant = Participant {
                            id: peer_id.clone(),
                            display_name: name,
                            role,
                            ping_ms: None,
                            drift_ms: None,
                            sync_status: SyncStatus::Synced,
                        };
                        let (room_state, participants) = state
                            .room
                            .add_participant(participant, direct_tx.clone())
                            .await;
                        let stream_token = match role {
                            AuthRole::Host => state.config.room_key.clone(),
                            AuthRole::Viewer => state.sessions.issue_viewer_token().await,
                        };
                        authed_role = Some(role);
                        send_direct(
                            &direct_tx,
                            &ServerMessage::Welcome {
                                peer_id: peer_id.clone(),
                                role,
                                stream_token,
                                state: room_state,
                                participants,
                            },
                        );
                    }
                    Err(err) => {
                        send_direct(
                            &direct_tx,
                            &ServerMessage::Error {
                                code: err.code(),
                                message: err.to_string(),
                            },
                        );
                    }
                }
            }
            ClientMessage::Ping { client_time_ms } => {
                send_direct(
                    &direct_tx,
                    &ServerMessage::Pong {
                        client_time_ms,
                        server_time_ms: now_ms(),
                    },
                );
            }
            other => {
                let Some(role) = authed_role else {
                    send_direct(
                        &direct_tx,
                        &ServerMessage::Error {
                            code: "unauthorized",
                            message: "authenticate before sending room commands".into(),
                        },
                    );
                    continue;
                };
                handle_authed_message(&state, &peer_id, role, other, &direct_tx).await;
            }
        }
    }

    if authed_role.is_some() {
        state.room.remove_participant(&peer_id).await;
    }
    writer_task.abort();
    debug!(peer_id = %peer_id, "websocket client disconnected");
}

async fn handle_authed_message(
    state: &AppState,
    peer_id: &str,
    role: AuthRole,
    msg: ClientMessage,
    direct_tx: &mpsc::UnboundedSender<String>,
) {
    match msg {
        ClientMessage::PlaybackControl { action, media_time } => {
            if let Err(err) = state
                .room
                .apply_playback_control(role, action, media_time)
                .await
            {
                send_direct(
                    direct_tx,
                    &ServerMessage::Error {
                        code: err.code(),
                        message: err.to_string(),
                    },
                );
            }
        }
        ClientMessage::SetMode { mode } => {
            if let Err(err) = state.room.set_mode(role, mode).await {
                send_direct(
                    direct_tx,
                    &ServerMessage::Error {
                        code: err.code(),
                        message: err.to_string(),
                    },
                );
            }
        }
        ClientMessage::SetHostOnly { host_only } => {
            if let Err(err) = state.room.set_host_only(role, host_only).await {
                send_direct(
                    direct_tx,
                    &ServerMessage::Error {
                        code: err.code(),
                        message: err.to_string(),
                    },
                );
            }
        }
        ClientMessage::ClientTelemetry {
            ping_ms,
            drift_ms,
            sync_status,
        } => {
            state
                .room
                .update_telemetry(peer_id, ping_ms, drift_ms, sync_status)
                .await;
        }
        ClientMessage::WebrtcStreamState { active } => {
            if let Err(err) = state
                .room
                .set_screen_share_state(peer_id, role, active)
                .await
            {
                send_direct(
                    direct_tx,
                    &ServerMessage::Error {
                        code: err.code(),
                        message: err.to_string(),
                    },
                );
            }
        }
        ClientMessage::WebrtcJoinStream { target_peer_id } => {
            state
                .room
                .send_to_peer(
                    &target_peer_id,
                    &ServerMessage::WebrtcJoinStream {
                        from_peer_id: peer_id.to_string(),
                    },
                )
                .await;
        }
        ClientMessage::WebrtcOffer {
            target_peer_id,
            sdp,
        } => {
            state
                .room
                .send_to_peer(
                    &target_peer_id,
                    &ServerMessage::WebrtcOffer {
                        from_peer_id: peer_id.to_string(),
                        sdp,
                    },
                )
                .await;
        }
        ClientMessage::WebrtcAnswer {
            target_peer_id,
            sdp,
        } => {
            state
                .room
                .send_to_peer(
                    &target_peer_id,
                    &ServerMessage::WebrtcAnswer {
                        from_peer_id: peer_id.to_string(),
                        sdp,
                    },
                )
                .await;
        }
        ClientMessage::WebrtcIce {
            target_peer_id,
            candidate,
        } => {
            state
                .room
                .send_to_peer(
                    &target_peer_id,
                    &ServerMessage::WebrtcIce {
                        from_peer_id: peer_id.to_string(),
                        candidate,
                    },
                )
                .await;
        }
        ClientMessage::Auth { .. } | ClientMessage::Ping { .. } => {}
    }
}

fn send_direct(tx: &mpsc::UnboundedSender<String>, msg: &ServerMessage) {
    if let Ok(json) = serde_json::to_string(msg) {
        let _ = tx.send(json);
    }
}

fn sanitize_name(raw: Option<&str>, role: AuthRole) -> String {
    let trimmed = raw.unwrap_or("").trim();
    if trimmed.is_empty() {
        return match role {
            AuthRole::Host => "Host".to_string(),
            AuthRole::Viewer => "Viewer".to_string(),
        };
    }
    trimmed.chars().take(24).collect()
}

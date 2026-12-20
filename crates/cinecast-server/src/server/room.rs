use std::{
    collections::HashMap,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc, RwLock};

use crate::{error::AppError, server::auth::AuthRole};

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoomMode {
    Cinema,
    Screen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncStatus {
    Synced,
    SoftSync,
    Buffering,
    Drift,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomState {
    pub mode: RoomMode,
    pub is_playing: bool,
    pub media_time: f64,
    pub server_timestamp_ms: u64,
    pub media_revision: u64,
    pub host_only_control: bool,
    pub media_title: Option<String>,
    pub screen_share_active: bool,
    pub screen_host_peer_id: Option<String>,
}

impl Default for RoomState {
    fn default() -> Self {
        Self {
            mode: RoomMode::Cinema,
            is_playing: false,
            media_time: 0.0,
            server_timestamp_ms: now_ms(),
            media_revision: 0,
            host_only_control: true,
            media_title: None,
            screen_share_active: false,
            screen_host_peer_id: None,
        }
    }
}

impl RoomState {
    pub fn projected_time(&self, at_ms: u64) -> f64 {
        if !self.is_playing {
            return self.media_time;
        }
        let elapsed_secs = at_ms.saturating_sub(self.server_timestamp_ms) as f64 / 1000.0;
        (self.media_time + elapsed_secs).max(0.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    pub id: String,
    pub display_name: String,
    pub role: AuthRole,
    pub ping_ms: Option<u32>,
    pub drift_ms: Option<i32>,
    pub sync_status: SyncStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackAction {
    Play,
    Pause,
    Seek,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Welcome {
        #[serde(rename = "peerId")]
        peer_id: String,
        role: AuthRole,
        #[serde(rename = "streamToken")]
        stream_token: String,
        state: RoomState,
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
        #[serde(rename = "serverTimeMs")]
        server_time_ms: u64,
    },
    WebrtcJoinStream {
        #[serde(rename = "fromPeerId")]
        from_peer_id: String,
    },
    WebrtcOffer {
        #[serde(rename = "fromPeerId")]
        from_peer_id: String,
        sdp: serde_json::Value,
    },
    WebrtcAnswer {
        #[serde(rename = "fromPeerId")]
        from_peer_id: String,
        sdp: serde_json::Value,
    },
    WebrtcIce {
        #[serde(rename = "fromPeerId")]
        from_peer_id: String,
        candidate: serde_json::Value,
    },
    Error {
        code: &'static str,
        message: String,
    },
}

struct RoomInner {
    state: RoomState,
    participants: HashMap<String, Participant>,
    senders: HashMap<String, mpsc::UnboundedSender<String>>,
}

pub struct RoomHub {
    inner: RwLock<RoomInner>,
    broadcast_tx: broadcast::Sender<String>,
}

impl Default for RoomHub {
    fn default() -> Self {
        Self::new()
    }
}

impl RoomHub {
    pub fn new() -> Self {
        let (broadcast_tx, _) = broadcast::channel(128);
        Self {
            inner: RwLock::new(RoomInner {
                state: RoomState::default(),
                participants: HashMap::new(),
                senders: HashMap::new(),
            }),
            broadcast_tx,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.broadcast_tx.subscribe()
    }

    pub async fn add_participant(
        &self,
        participant: Participant,
        tx: mpsc::UnboundedSender<String>,
    ) -> (RoomState, Vec<Participant>) {
        let (state, list) = {
            let mut guard = self.inner.write().await;
            let id = participant.id.clone();
            guard.participants.insert(id.clone(), participant);
            guard.senders.insert(id, tx);
            (
                guard.state.clone(),
                sorted_participants(&guard.participants),
            )
        };

        self.broadcast_json(&ServerMessage::Participants {
            participants: list.clone(),
        });
        (state, list)
    }

    pub async fn remove_participant(&self, peer_id: &str) {
        let (list, cleared_stream) = {
            let mut guard = self.inner.write().await;
            guard.participants.remove(peer_id);
            guard.senders.remove(peer_id);
            let mut cleared = None;
            if guard.state.screen_host_peer_id.as_deref() == Some(peer_id) {
                guard.state.screen_share_active = false;
                guard.state.screen_host_peer_id = None;
                guard.state.server_timestamp_ms = now_ms();
                cleared = Some(guard.state.clone());
            }
            (sorted_participants(&guard.participants), cleared)
        };

        self.broadcast_json(&ServerMessage::Participants { participants: list });
        if let Some(state) = cleared_stream {
            self.broadcast_json(&ServerMessage::RoomState { state });
        }
    }

    pub async fn apply_playback_control(
        &self,
        role: AuthRole,
        action: PlaybackAction,
        media_time: Option<f64>,
    ) -> Result<RoomState, AppError> {
        let updated = {
            let mut guard = self.inner.write().await;
            if guard.state.host_only_control && role != AuthRole::Host {
                return Err(AppError::Forbidden("playback controlled by host".into()));
            }
            let now = now_ms();
            let current_time = media_time
                .unwrap_or_else(|| guard.state.projected_time(now))
                .max(0.0);

            match action {
                PlaybackAction::Play => {
                    guard.state.is_playing = true;
                    guard.state.media_time = current_time;
                }
                PlaybackAction::Pause => {
                    guard.state.is_playing = false;
                    guard.state.media_time = current_time;
                }
                PlaybackAction::Seek => {
                    guard.state.media_time = current_time;
                }
            }
            guard.state.server_timestamp_ms = now;
            guard.state.clone()
        };

        self.broadcast_json(&ServerMessage::RoomState {
            state: updated.clone(),
        });
        Ok(updated)
    }

    pub async fn set_mode(&self, role: AuthRole, mode: RoomMode) -> Result<RoomState, AppError> {
        if role != AuthRole::Host {
            return Err(AppError::Forbidden("only host can switch room mode".into()));
        }

        let updated = {
            let mut guard = self.inner.write().await;
            let now = now_ms();
            if guard.state.mode != mode {
                guard.state.mode = mode;
                if mode == RoomMode::Screen {
                    guard.state.is_playing = false;
                }
                guard.state.server_timestamp_ms = now;
            }
            guard.state.clone()
        };

        self.broadcast_json(&ServerMessage::RoomState {
            state: updated.clone(),
        });
        Ok(updated)
    }

    pub async fn set_host_only(
        &self,
        role: AuthRole,
        host_only: bool,
    ) -> Result<RoomState, AppError> {
        if role != AuthRole::Host {
            return Err(AppError::Forbidden(
                "only host can change control policy".into(),
            ));
        }

        let updated = {
            let mut guard = self.inner.write().await;
            guard.state.host_only_control = host_only;
            guard.state.server_timestamp_ms = now_ms();
            guard.state.clone()
        };

        self.broadcast_json(&ServerMessage::RoomState {
            state: updated.clone(),
        });
        Ok(updated)
    }

    pub async fn set_media_loaded(&self, title: String) -> RoomState {
        let updated = {
            let mut guard = self.inner.write().await;
            guard.state.mode = RoomMode::Cinema;
            guard.state.media_title = Some(title);
            guard.state.media_revision = guard.state.media_revision.saturating_add(1);
            guard.state.media_time = 0.0;
            guard.state.is_playing = false;
            guard.state.server_timestamp_ms = now_ms();
            guard.state.clone()
        };

        self.broadcast_json(&ServerMessage::RoomState {
            state: updated.clone(),
        });
        updated
    }

    pub async fn set_screen_share_state(
        &self,
        peer_id: &str,
        role: AuthRole,
        active: bool,
    ) -> Result<RoomState, AppError> {
        if role != AuthRole::Host {
            return Err(AppError::Forbidden("only host can share screen".into()));
        }

        let updated = {
            let mut guard = self.inner.write().await;
            guard.state.screen_share_active = active;
            guard.state.screen_host_peer_id = if active {
                Some(peer_id.to_string())
            } else {
                None
            };
            if active {
                guard.state.mode = RoomMode::Screen;
                guard.state.is_playing = false;
            }
            guard.state.server_timestamp_ms = now_ms();
            guard.state.clone()
        };

        self.broadcast_json(&ServerMessage::RoomState {
            state: updated.clone(),
        });
        Ok(updated)
    }

    pub async fn update_telemetry(
        &self,
        peer_id: &str,
        ping_ms: Option<u32>,
        drift_ms: Option<i32>,
        sync_status: SyncStatus,
    ) {
        let list = {
            let mut guard = self.inner.write().await;
            if let Some(p) = guard.participants.get_mut(peer_id) {
                p.ping_ms = ping_ms;
                p.drift_ms = drift_ms;
                p.sync_status = sync_status;
                Some(sorted_participants(&guard.participants))
            } else {
                None
            }
        };

        if let Some(participants) = list {
            self.broadcast_json(&ServerMessage::Participants { participants });
        }
    }

    pub async fn send_to_peer(&self, target_peer_id: &str, msg: &ServerMessage) {
        let Ok(json) = serde_json::to_string(msg) else {
            return;
        };
        let tx = {
            let guard = self.inner.read().await;
            guard.senders.get(target_peer_id).cloned()
        };
        if let Some(sender) = tx {
            let _ = sender.send(json);
        }
    }

    pub async fn snapshot(&self) -> RoomState {
        let guard = self.inner.read().await;
        guard.state.clone()
    }

    fn broadcast_json(&self, msg: &ServerMessage) {
        if let Ok(json) = serde_json::to_string(msg) {
            let _ = self.broadcast_tx.send(json);
        }
    }
}

fn sorted_participants(map: &HashMap<String, Participant>) -> Vec<Participant> {
    let mut list: Vec<Participant> = map.values().cloned().collect();
    list.sort_by(|a, b| match (a.role, b.role) {
        (AuthRole::Host, AuthRole::Viewer) => std::cmp::Ordering::Less,
        (AuthRole::Viewer, AuthRole::Host) => std::cmp::Ordering::Greater,
        _ => a
            .display_name
            .cmp(&b.display_name)
            .then_with(|| a.id.cmp(&b.id)),
    });
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn enforces_host_only_control() {
        let hub = RoomHub::new();
        assert!(hub.set_host_only(AuthRole::Viewer, true).await.is_err());

        let state = hub.set_host_only(AuthRole::Host, true).await.unwrap();
        assert!(state.host_only_control);

        assert!(hub
            .apply_playback_control(AuthRole::Viewer, PlaybackAction::Play, Some(5.0))
            .await
            .is_err());

        let played = hub
            .apply_playback_control(AuthRole::Host, PlaybackAction::Play, Some(12.5))
            .await
            .unwrap();
        assert!(played.is_playing);
        assert!((played.media_time - 12.5).abs() < f64::EPSILON);
    }

    #[test]
    fn projects_media_time_only_when_playing() {
        let paused = RoomState {
            is_playing: false,
            media_time: 10.0,
            server_timestamp_ms: 1000,
            ..RoomState::default()
        };
        assert!((paused.projected_time(5000) - 10.0).abs() < f64::EPSILON);

        let playing = RoomState {
            is_playing: true,
            media_time: 10.0,
            server_timestamp_ms: 1000,
            ..RoomState::default()
        };
        assert!((playing.projected_time(3500) - 12.5).abs() < f64::EPSILON);
    }
}

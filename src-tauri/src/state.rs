use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU16, Ordering},
        Arc,
    },
};

use tokio_util::sync::CancellationToken;

use crate::{
    config::ServerConfig,
    media::MediaSessionManager,
    player::MpvManager,
    process::ProcessRegistry,
    server::{auth::SessionStore, room::RoomHub},
    tunnel::TunnelManager,
};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<ServerConfig>,
    pub processes: Arc<ProcessRegistry>,
    pub room: Arc<RoomHub>,
    pub sessions: Arc<SessionStore>,
    pub media: Arc<MediaSessionManager>,
    pub mpv: Arc<MpvManager>,
    pub tunnel: Arc<TunnelManager>,
    pub cancel: CancellationToken,
    pub bound_port: Arc<AtomicU16>,
    pub frontend_dir: PathBuf,
}

impl AppState {
    pub fn new(config: ServerConfig, frontend_dir: PathBuf) -> Self {
        let preferred = config.preferred_port;
        let mpv_available = config.binaries.mpv.is_some();
        Self {
            config: Arc::new(config),
            processes: Arc::new(ProcessRegistry::new()),
            room: Arc::new(RoomHub::new()),
            sessions: Arc::new(SessionStore::new()),
            media: Arc::new(MediaSessionManager::new()),
            mpv: Arc::new(MpvManager::new(mpv_available)),
            tunnel: Arc::new(TunnelManager::new()),
            cancel: CancellationToken::new(),
            bound_port: Arc::new(AtomicU16::new(preferred)),
            frontend_dir,
        }
    }

    pub fn set_bound_port(&self, port: u16) {
        self.bound_port.store(port, Ordering::Relaxed);
    }

    pub fn port(&self) -> u16 {
        self.bound_port.load(Ordering::Relaxed)
    }
}

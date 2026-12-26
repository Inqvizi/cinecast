use std::{
    path::PathBuf,
    sync::{mpsc as std_mpsc, Arc},
    time::{Duration, Instant},
};

use cinecast_server::tunnel::TunnelStatus;
use gpui::{
    div, img, prelude::*, px, svg, ClipboardItem, Context, FocusHandle, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, RenderImage,
    SharedString, Window, WindowControlArea,
};

use crate::{
    core::{
        host::{HostCommand, HostController, HostEvent, HostInfo},
        i18n::I18n,
        libmpv::LibMpvPlayer,
        mpv_ipc::TrackKind,
        protocol::{
            format_timecode, now_ms, parse_room_url, AuthRole, Participant, PlaybackAction,
            RoomMode, RoomState, SyncStatus,
        },
        storage::DesktopConfig,
        sync::{DriftDecision, SyncEngine},
        ws_client::{WsCommand, WsEvent, WsWorker},
    },
    ui::theme::{
        c, AccentPalette, AccentPreset, BG, BORDER, BORDER_ACTIVE, ELEVATED, HOVER, STATUS_ERR,
        STATUS_OK, STATUS_WARN, SURFACE, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
    },
};

const TOPBAR_HEIGHT: f32 = 44.0;
const TRANSPORT_HEIGHT: f32 = 60.0;
const DRAWER_WIDTH: f32 = 292.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveDrawer {
    None,
    Share,
    Join,
    Hud,
    Tracks,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFieldTarget {
    Url,
    Pin,
    Name,
    CustomDomain,
}

#[derive(Debug)]
enum PickerResult {
    Movie(PathBuf),
    Subtitle(PathBuf),
    LibMpvDll(PathBuf),
}

pub struct CineCastApp {
    i18n: I18n,
    config: DesktopConfig,
    focus_handle: FocusHandle,

    drawer: ActiveDrawer,
    active_input: Option<TextFieldTarget>,
    input_select_all: bool,
    initial_focus_done: bool,
    dragging_timeline: bool,
    scrub_time: f64,
    dragging_volume: bool,

    url_input: String,
    pin_input: String,
    name_input: String,
    custom_domain_input: String,

    connected: bool,
    authenticated: bool,
    is_remote_viewer: bool,
    peer_id: Option<String>,
    role: AuthRole,
    base_url: Option<String>,
    invite_url: Option<String>,
    stream_token: Option<String>,
    status_text: String,

    room_state: RoomState,
    participants: Vec<Participant>,
    sync_engine: SyncEngine,
    last_drift_ms: i32,
    last_sync_status: SyncStatus,

    ws: Option<WsWorker>,
    ws_rx: Option<std_mpsc::Receiver<WsEvent>>,
    host: Option<HostController>,
    host_rx: Option<std_mpsc::Receiver<HostEvent>>,
    host_info: Option<HostInfo>,
    host_tunnel: TunnelStatus,
    host_screen_active: bool,
    host_screen_starting: bool,
    host_screen_preview: bool,
    host_screen_error: Option<String>,
    host_screen_label: Option<String>,
    viewer_screen_loaded: bool,
    screen_source: String,
    screen_height: u32,
    screen_fps: u32,
    screen_bitrate_mbps: u32,
    screen_windows: Vec<String>,
    screen_picker_tab: u8,
    screen_sources: Vec<crate::core::capture_preview::CaptureSourceItem>,
    screen_sources_loading: bool,
    screen_sources_tx: std_mpsc::Sender<Vec<crate::core::capture_preview::CaptureSourceItem>>,
    screen_sources_rx: std_mpsc::Receiver<Vec<crate::core::capture_preview::CaptureSourceItem>>,
    host_media_summary: Option<String>,
    pending_host_media: Option<PathBuf>,

    picker_tx: std_mpsc::Sender<PickerResult>,
    picker_rx: std_mpsc::Receiver<PickerResult>,
    update_tx: std_mpsc::Sender<crate::core::updater::UpdateEvent>,
    update_rx: std_mpsc::Receiver<crate::core::updater::UpdateEvent>,
    available_update: Option<crate::core::updater::UpdateInfo>,
    update_downloading: bool,

    mpv: LibMpvPlayer,
    pending_drop_images: Vec<Arc<RenderImage>>,
    loaded_revision: u64,
    last_sync_tick: Instant,
    last_telemetry_tick: Instant,
    anim_tick: u64,
    last_anim_at: Instant,
    update_anim_start: Instant,
    last_mouse_move_at: Instant,
    controls_hidden: bool,
    hover_timeline_ratio: Option<f32>,
    osd: Option<(String, Instant)>,
    show_whats_new: bool,
    toast: Option<(String, u32, Instant)>,
    is_fullscreen: bool,
}

fn icon(path: &'static str, size_px: f32, color_hex: u32) -> impl IntoElement {
    svg()
        .path(path)
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .text_color(c(color_hex))
}

impl CineCastApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut config = DesktopConfig::load();
        let show_whats_new = crate::core::whats_new::should_show_whats_new(
            &config.last_seen_version,
            crate::core::whats_new::CURRENT_VERSION,
        );
        if config.last_seen_version.trim().is_empty() {
            config.last_seen_version = crate::core::whats_new::CURRENT_VERSION.to_string();
            config.save();
        }
        let i18n = I18n::load();
        let mpv = LibMpvPlayer::new(config.mpv_override_path.as_deref());
        let status_text = match &mpv.dll_path {
            Some(_) => String::new(),
            None => i18n
                .ui(
                    config.lang,
                    "libmpv-2.dll not found — place it beside the exe or select it in CC",
                    "libmpv-2.dll не знайдено — покладіть поруч з exe або оберіть у CC",
                )
                .to_string(),
        };
        let default_url = config
            .recent_rooms
            .first()
            .map(|r| r.url.clone())
            .unwrap_or_else(|| "http://127.0.0.1:38420".to_string());
        let name_input = config.display_name.clone();
        let custom_domain_input = config.custom_domain.clone();
        let mut sync_engine = SyncEngine::new();
        sync_engine.relaxed = config.relaxed_sync;
        let (picker_tx, picker_rx) = std_mpsc::channel();
        let (update_tx, update_rx) = std_mpsc::channel();
        let (screen_sources_tx, screen_sources_rx) = std_mpsc::channel();
        crate::core::updater::spawn_update_check(update_tx.clone());
        crate::core::capture_preview::spawn_capture_sources_scan(screen_sources_tx.clone());

        // Start embedded Host server automatically on launch, matching the web/Tauri UX.
        let (host_ctrl, host_rx) = HostController::start();

        // Adaptive loop: silky 60fps (16ms) when libmpv renders or update animation runs, calm when idle.
        cx.spawn(async move |this, cx| loop {
            let needs_60fps = this
                .read_with(cx, |app, _| app.mpv.is_active() || app.update_downloading)
                .unwrap_or(false);
            let wait_ms = if needs_60fps { 16 } else { 100 };
            cx.background_executor()
                .timer(Duration::from_millis(wait_ms))
                .await;
            let ok = this.update(cx, |app, cx| {
                if app.tick_workers() {
                    cx.notify();
                }
            });
            if ok.is_err() {
                break;
            }
        })
        .detach();

        Self {
            i18n,
            config,
            focus_handle: cx.focus_handle(),
            drawer: ActiveDrawer::None,
            active_input: None,
            input_select_all: false,
            initial_focus_done: false,
            dragging_timeline: false,
            scrub_time: 0.0,
            dragging_volume: false,
            url_input: default_url,
            pin_input: String::new(),
            name_input,
            custom_domain_input,
            connected: false,
            authenticated: false,
            is_remote_viewer: false,
            peer_id: None,
            role: AuthRole::Host,
            base_url: None,
            invite_url: None,
            stream_token: None,
            status_text,
            room_state: RoomState::default(),
            participants: Vec::new(),
            sync_engine,
            last_drift_ms: 0,
            last_sync_status: SyncStatus::Synced,
            ws: None,
            ws_rx: None,
            host: Some(host_ctrl),
            host_rx: Some(host_rx),
            host_info: None,
            host_tunnel: TunnelStatus::Stopped,
            host_screen_active: false,
            host_screen_starting: false,
            host_screen_preview: false,
            host_screen_error: None,
            host_screen_label: None,
            viewer_screen_loaded: false,
            screen_source: "desktop".to_string(),
            screen_height: 1080,
            screen_fps: 60,
            screen_bitrate_mbps: 6,
            screen_windows: crate::core::host::list_open_windows(),
            screen_picker_tab: 0,
            screen_sources: Vec::new(),
            screen_sources_loading: true,
            screen_sources_tx,
            screen_sources_rx,
            host_media_summary: None,
            pending_host_media: None,
            picker_tx,
            picker_rx,
            update_tx,
            update_rx,
            available_update: None,
            update_downloading: false,
            mpv,
            pending_drop_images: Vec::new(),
            loaded_revision: 0,
            last_sync_tick: Instant::now(),
            last_telemetry_tick: Instant::now(),
            anim_tick: 0,
            last_anim_at: Instant::now(),
            update_anim_start: Instant::now(),
            last_mouse_move_at: Instant::now(),
            controls_hidden: false,
            hover_timeline_ratio: None,
            osd: None,
            show_whats_new,
            toast: None,
            is_fullscreen: false,
        }
    }

    fn accent(&self) -> AccentPalette {
        self.config.accent.palette()
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((
            msg.into(),
            STATUS_OK,
            Instant::now() + Duration::from_millis(2400),
        ));
    }

    fn show_error_toast(&mut self, raw: &str) {
        let friendly = crate::core::errors::humanize_error(raw, self.config.lang);
        self.toast = Some((
            friendly.clone(),
            STATUS_ERR,
            Instant::now() + Duration::from_millis(5500),
        ));
        self.status_text = friendly;
    }

    fn anim_dots(&self) -> &'static str {
        match self.anim_tick % 4 {
            0 => "",
            1 => ".",
            2 => "..",
            _ => "...",
        }
    }

    fn flash_osd(&mut self, text: impl Into<String>) {
        self.osd = Some((text.into(), Instant::now() + Duration::from_millis(850)));
    }

    fn t(&self, en: &'static str, uk: &'static str) -> &'static str {
        self.i18n.ui(self.config.lang, en, uk)
    }

    fn toggle_drawer(&mut self, next: ActiveDrawer) {
        self.last_mouse_move_at = Instant::now();
        self.controls_hidden = false;
        self.drawer = if self.drawer == next {
            ActiveDrawer::None
        } else {
            next
        };
    }

    fn connect_remote(&mut self) {
        let Some(parsed) = parse_room_url(&self.url_input) else {
            self.status_text = self
                .t("Invalid room URL", "Невірне посилання кімнати")
                .to_string();
            return;
        };
        let pin = {
            let clean: String = self
                .pin_input
                .chars()
                .filter(|c| c.is_ascii_digit())
                .collect();
            if clean.len() == 4 {
                Some(clean)
            } else {
                None
            }
        };
        if parsed.key.is_none() && pin.is_none() {
            self.status_text = self
                .t(
                    "Provide ?key=... in URL or a 4-digit PIN",
                    "Додайте ?key=... у посилання або 4-значний PIN",
                )
                .to_string();
            return;
        }

        self.disconnect_ws();
        let display_name = self.name_input.trim().to_string();
        let final_name = if display_name.is_empty() {
            "Desktop".to_string()
        } else {
            display_name
        };

        self.config.display_name = final_name.clone();
        self.config.push_recent_room(
            parsed.invite_url(),
            parsed.base_url.clone(),
            now_ms() / 1000,
        );
        self.config.save();

        let (worker, rx) =
            WsWorker::spawn(parsed.ws_url(), parsed.key.clone(), pin, None, final_name);
        self.base_url = Some(parsed.base_url.clone());
        self.invite_url = Some(parsed.invite_url());
        self.is_remote_viewer = true;
        self.ws = Some(worker);
        self.ws_rx = Some(rx);
        self.status_text = self.t("Connecting...", "Підключення...").to_string();
    }

    fn reconnect_local_host(&mut self) {
        self.disconnect_ws();
        self.is_remote_viewer = false;
        if let Some(info) = &self.host_info {
            let (worker, rx) = WsWorker::spawn(
                info.local_ws_url(),
                Some(info.room_key.clone()),
                None,
                Some(info.host_token.clone()),
                self.config.display_name.clone(),
            );
            self.base_url = Some(format!("http://127.0.0.1:{}", info.port));
            self.invite_url = Some(info.primary_lan_url());
            self.ws = Some(worker);
            self.ws_rx = Some(rx);
            self.role = AuthRole::Host;
        }
    }

    fn disconnect_ws(&mut self) {
        self.mpv.stop();
        self.ws = None;
        self.ws_rx = None;
        self.connected = false;
        self.authenticated = false;
        self.peer_id = None;
        self.stream_token = None;
        self.participants.clear();
        self.loaded_revision = 0;
        self.sync_engine.reset();
        self.last_drift_ms = 0;
        self.last_sync_status = SyncStatus::Synced;
    }

    fn send_control(&self, action: PlaybackAction, media_time: f64) {
        if let Some(ws) = &self.ws {
            ws.send(WsCommand::PlaybackControl { action, media_time });
        }
    }

    fn current_target_time(&self) -> f64 {
        self.room_state
            .projected_time_with_offset(self.sync_engine.clock_offset_ms)
    }

    fn effective_volume(&self) -> f64 {
        if self.config.muted {
            0.0
        } else {
            self.config.volume as f64
        }
    }

    fn spawn_movie_picker(&self) {
        let tx = self.picker_tx.clone();
        std::thread::spawn(move || {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Video", &["mkv", "mp4", "mov", "webm"])
                .pick_file()
            {
                let _ = tx.send(PickerResult::Movie(path));
            }
        });
    }

    fn spawn_subtitle_picker(&self) {
        let tx = self.picker_tx.clone();
        std::thread::spawn(move || {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Subtitles", &["srt", "vtt", "ass", "ssa"])
                .pick_file()
            {
                let _ = tx.send(PickerResult::Subtitle(path));
            }
        });
    }

    fn spawn_libmpv_picker(&self) {
        let tx = self.picker_tx.clone();
        std::thread::spawn(move || {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("libmpv DLL", &["dll"])
                .pick_file()
            {
                let _ = tx.send(PickerResult::LibMpvDll(path));
            }
        });
    }

    fn tick_workers(&mut self) -> bool {
        let mut dirty = false;

        // 1. Drain non-blocking native file dialog results.
        let mut picked = Vec::new();
        while let Ok(res) = self.picker_rx.try_recv() {
            picked.push(res);
        }
        if !picked.is_empty() {
            dirty = true;
        }
        for res in picked {
            match res {
                PickerResult::Movie(path) => {
                    if self.is_remote_viewer {
                        self.reconnect_local_host();
                    }
                    if let Some(host) = &self.host {
                        if self.host_info.is_some() {
                            host.send(HostCommand::LoadMedia { path });
                        } else {
                            self.pending_host_media = Some(path);
                        }
                    }
                }
                PickerResult::Subtitle(path) => {
                    self.mpv.add_external_subtitle(&path.to_string_lossy());
                }
                PickerResult::LibMpvDll(path) => {
                    let path_str = path.to_string_lossy().into_owned();
                    self.config.mpv_override_path = Some(path_str.clone());
                    self.config.save();
                    self.mpv.shutdown();
                    self.mpv = LibMpvPlayer::new(Some(&path_str));
                    self.loaded_revision = 0;
                    self.status_text.clear();
                }
            }
        }

        // 2. Drain embedded Host server events.
        let mut host_events = Vec::new();
        if let Some(rx) = &self.host_rx {
            while let Ok(ev) = rx.try_recv() {
                host_events.push(ev);
            }
        }
        if !host_events.is_empty() {
            dirty = true;
        }
        for ev in host_events {
            match ev {
                HostEvent::Started(info) => {
                    let ws_url = info.local_ws_url();
                    let base_url = format!("http://127.0.0.1:{}", info.port);
                    let invite = info.primary_lan_url();
                    let token = info.host_token.clone();
                    let key = info.room_key.clone();
                    let name = self.config.display_name.clone();
                    self.host_info = Some(info);

                    if !self.is_remote_viewer {
                        let (worker, rx) =
                            WsWorker::spawn(ws_url, Some(key), None, Some(token), name);
                        self.base_url = Some(base_url);
                        self.invite_url = Some(invite);
                        self.ws = Some(worker);
                        self.ws_rx = Some(rx);
                    }

                    if let Some(pending) = self.pending_host_media.take() {
                        if let Some(host) = &self.host {
                            host.send(HostCommand::LoadMedia { path: pending });
                        }
                    }
                }
                HostEvent::MediaLoaded {
                    file_name: _,
                    duration,
                    video_codec,
                    audio_tracks,
                    sub_tracks,
                } => {
                    if !self.is_remote_viewer {
                        self.host_media_summary = Some(format!(
                            "{video_codec} · {} · A:{audio_tracks} S:{sub_tracks}",
                            format_timecode(duration)
                        ));
                        self.status_text.clear();
                    }
                }
                HostEvent::Tunnel(status) => {
                    self.host_tunnel = status;
                }
                HostEvent::Screen(status) => {
                    if self.is_remote_viewer {
                        continue;
                    }
                    self.host_screen_starting = false;
                    self.host_screen_error = None;
                    self.host_screen_active = status.active;
                    if status.active {
                        self.host_screen_label = Some(format!(
                            "{}x{} · {}fps · {} Mbps · {}",
                            status.width, status.height, status.fps, status.bitrate_mbps, status.backend
                        ));
                        self.status_text.clear();
                        self.show_toast(
                            self.t("Screen capture is LIVE", "Трансляцію екрана запущено"),
                        );
                        if self.host_screen_preview {
                            if let Some(info) = &self.host_info {
                                let url =
                                    format!("http://127.0.0.1:{}/api/screen/stream.ts", info.port);
                                let _ = self.mpv.open(&url, 0.0, false, 0.0, true);
                            }
                        }
                    } else {
                        self.host_screen_preview = false;
                        self.host_screen_label = None;
                        self.status_text.clear();
                        if self.room_state.mode == RoomMode::Screen {
                            self.mpv.stop();
                        }
                    }
                }
                HostEvent::Status(msg) => {
                    let localized = match msg.as_str() {
                        "Downloading FFmpeg (first-time setup)..." => self.t(
                            "Downloading FFmpeg (first-time setup)...",
                            "Завантаження FFmpeg (перший запуск)...",
                        ),
                        "FFmpeg ready" => self.t("FFmpeg ready", "FFmpeg готовий"),
                        "Downloading Cloudflare Tunnel (first-time setup)..." => self.t(
                            "Downloading Cloudflare Tunnel (first-time setup)...",
                            "Завантаження Cloudflare Tunnel (перший запуск)...",
                        ),
                        "Cloudflare Tunnel ready" => self.t(
                            "Cloudflare Tunnel ready",
                            "Cloudflare Tunnel готовий",
                        ),
                        _ => msg.as_str(),
                    };
                    self.show_toast(localized);
                }
                HostEvent::Error(msg) => {
                    let friendly = crate::core::errors::humanize_error(&msg, self.config.lang);
                    if self.host_screen_starting {
                        self.host_screen_starting = false;
                        self.host_screen_error = Some(friendly.clone());
                    }
                    self.show_error_toast(&msg);
                }
                HostEvent::Stopped => {
                    self.host_info = None;
                }
            }
        }

        // 2b. Drain background Screen Share thumbnail scans.
        let mut latest_sources = None;
        while let Ok(items) = self.screen_sources_rx.try_recv() {
            latest_sources = Some(items);
        }
        if let Some(items) = latest_sources {
            self.screen_sources = items;
            self.screen_sources_loading = false;
        }

        // 3. Drain WebSocket events.
        let mut events = Vec::new();
        if let Some(rx) = &self.ws_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        if !events.is_empty() {
            dirty = true;
        }
        for ev in events {
            match ev {
                WsEvent::Connected => {
                    self.connected = true;
                }
                WsEvent::Disconnected(reason) => {
                    self.connected = false;
                    self.authenticated = false;
                    self.peer_id = None;
                    self.stream_token = None;
                    self.participants.clear();
                    self.viewer_screen_loaded = false;
                    self.sync_engine.reset();
                    self.mpv.stop();
                    self.loaded_revision = 0;
                    self.show_error_toast(&reason);
                }
                WsEvent::Welcome {
                    peer_id,
                    role,
                    stream_token,
                    state,
                    participants,
                } => {
                    self.authenticated = true;
                    self.peer_id = Some(peer_id);
                    self.role = role;
                    self.stream_token = Some(stream_token);
                    self.room_state = state;
                    self.participants = participants;
                    if self.drawer == ActiveDrawer::Join {
                        self.drawer = ActiveDrawer::None;
                    }
                    if self.is_remote_viewer {
                        self.status_text = self.t("Connected", "Підключено").to_string();
                    }
                }
                WsEvent::RoomState(state) => {
                    self.room_state = state;
                }
                WsEvent::Participants(list) => {
                    self.participants = list;
                }
                WsEvent::Pong {
                    client_send_ms,
                    server_time_ms,
                    client_recv_ms,
                } => {
                    self.sync_engine
                        .record_pong(client_send_ms, server_time_ms, client_recv_ms);
                }
                WsEvent::Error(msg) => {
                    self.show_error_toast(&msg);
                }
            }
        }

        // 3b. Drain background GitHub Releases auto-updater events.
        while let Ok(ev) = self.update_rx.try_recv() {
            dirty = true;
            match ev {
                crate::core::updater::UpdateEvent::Available(info) => {
                    self.available_update = Some(info);
                }
                crate::core::updater::UpdateEvent::Downloading => {
                    self.update_downloading = true;
                    self.update_anim_start = Instant::now();
                    self.show_toast(
                        self.t("Downloading update...", "Завантаження оновлення...")
                            .to_string(),
                    );
                }
                crate::core::updater::UpdateEvent::ReadyToRestart => {
                    self.update_downloading = false;
                    self.show_toast(
                        self.t("Installing update — restarting...", "Встановлення — перезапуск...")
                            .to_string(),
                    );
                    if let Some(host) = self.host.take() {
                        host.shutdown();
                    }
                    self.mpv.shutdown();
                    std::process::exit(0);
                }
                crate::core::updater::UpdateEvent::Error(msg) => {
                    self.update_downloading = false;
                    self.show_error_toast(&msg);
                }
            }
        }

        // 4. Drain latest libmpv rendered frame & telemetry snapshots.
        let (old_frames, err, mpv_changed) = self.mpv.poll_events();
        if mpv_changed {
            dirty = true;
        }
        // Bound pending_drop_images so minimized/throttled windows (where render() is paused)
        // can NEVER accumulate unbounded 3.5 MB RenderImage frames (fixes the 2.45 GB RAM leak!).
        self.pending_drop_images.extend(old_frames);
        const MAX_PENDING_DROPS: usize = 2;
        if self.pending_drop_images.len() > MAX_PENDING_DROPS {
            let excess = self.pending_drop_images.len() - MAX_PENDING_DROPS;
            self.pending_drop_images.drain(0..excess);
        }
        if let Some(msg) = err {
            self.status_text = msg;
            dirty = true;
        }

        if self.authenticated
            && self.room_state.mode == RoomMode::Cinema
            && self.room_state.media_revision > 0
            && self.room_state.media_revision != self.loaded_revision
        {
            if let (Some(base_url), Some(token)) = (&self.base_url, &self.stream_token) {
                let stream_url = format!("{base_url}/api/media/stream?key={token}");
                let start = self.current_target_time();
                match self.mpv.open(
                    &stream_url,
                    start,
                    !self.room_state.is_playing,
                    self.effective_volume(),
                    self.config.hwdec_enabled,
                ) {
                    Ok(()) => {
                        self.loaded_revision = self.room_state.media_revision;
                        self.mpv.set_cache_mb(self.config.cache_mb);
                        self.mpv.set_sub_scale(self.config.sub_scale);
                        self.mpv.set_sub_delay(self.config.sub_offset);
                        self.sync_engine
                            .suppress_remote_echo(Duration::from_secs(2));
                    }
                    Err(e) => {
                        self.status_text = e;
                    }
                }
            }
        }

        // 4b. Auto-open live Screen Share HLS stream for desktop viewers (no browser needed!).
        if self.authenticated && !self.is_host() {
            if self.room_state.mode == RoomMode::Screen {
                if !self.viewer_screen_loaded {
                    if let Some(base_url) = self.base_url.clone() {
                        let stream_url = format!("{base_url}/api/screen/stream.ts");
                        let _ = self
                            .mpv
                            .open(&stream_url, 0.0, false, self.effective_volume(), true);
                        self.viewer_screen_loaded = true;
                        dirty = true;
                    }
                }
            } else {
                self.viewer_screen_loaded = false;
            }
        }

        // 5. Apply sync engine drift policy every 450ms (Cinema Mode only — never pause/seek live Screen Share!).
        if self.mpv.is_active() && self.last_sync_tick.elapsed() >= Duration::from_millis(450) {
            self.last_sync_tick = Instant::now();
            if self.room_state.mode == RoomMode::Screen {
                self.mpv.set_pause(false);
                self.mpv.set_speed(1.0);
                self.mpv.set_volume(if self.is_host() {
                    0.0
                } else {
                    self.effective_volume()
                });
            } else {
                let target = self.current_target_time();
                self.mpv.set_pause(!self.room_state.is_playing);
                self.mpv.set_volume(self.effective_volume());

                if !self.sync_engine.is_echo_suppressed() {
                    let decision = self.sync_engine.evaluate_drift(
                        self.mpv.snapshot.time_pos,
                        target,
                        self.room_state.is_playing,
                    );
                    self.last_drift_ms = decision.drift_ms();
                    self.last_sync_status = decision.status();

                    match decision {
                        DriftDecision::Synced { speed, .. }
                        | DriftDecision::SoftSync { speed, .. } => {
                            self.mpv.set_speed(speed);
                        }
                        DriftDecision::HardSeek { target_time, .. } => {
                            self.last_sync_status = SyncStatus::Buffering;
                            self.mpv.set_speed(1.0);
                            self.mpv.seek_absolute(target_time);
                            self.sync_engine
                                .suppress_remote_echo(Duration::from_millis(900));
                        }
                    }
                }
            }
        }

        // 6. Send participant telemetry every 3 seconds (fixed SyncStatus enum!).
        if self.authenticated && self.last_telemetry_tick.elapsed() >= Duration::from_secs(3) {
            self.last_telemetry_tick = Instant::now();
            if let Some(ws) = &self.ws {
                ws.send(WsCommand::Telemetry {
                    ping_ms: self.sync_engine.best_rtt_ms,
                    drift_ms: Some(self.last_drift_ms),
                    sync_status: self.last_sync_status,
                });
            }
        }

        // Auto-hide top & bottom bars after 3.0s of inactivity during active Cinema playback.
        let can_autohide = self.authenticated
            && self.mpv.is_active()
            && self.room_state.mode == RoomMode::Cinema
            && self.room_state.is_playing
            && self.drawer == ActiveDrawer::None
            && !self.dragging_timeline
            && !self.dragging_volume;
        let should_hide = can_autohide
            && self.config.autohide_ms > 0
            && self.last_mouse_move_at.elapsed() >= Duration::from_millis(self.config.autohide_ms);
        if should_hide != self.controls_hidden {
            self.controls_hidden = should_hide;
            dirty = true;
        }

        // Continuous 60fps animation while downloading an update; 220ms for dot indicators; 0 ticks idle.
        if self.update_downloading {
            dirty = true;
        }
        let is_buffering = self.mpv.is_active()
            && self.room_state.mode == RoomMode::Cinema
            && self.room_state.is_playing
            && self.mpv.snapshot.cache_duration < 0.5;
        let needs_anim = self.host_screen_starting
            || is_buffering
            || matches!(self.host_tunnel, TunnelStatus::Starting);
        if needs_anim && self.last_anim_at.elapsed() >= Duration::from_millis(220) {
            self.last_anim_at = Instant::now();
            self.anim_tick = self.anim_tick.wrapping_add(1);
            dirty = true;
        }

        if let Some((_, expires)) = &self.osd {
            if Instant::now() >= *expires {
                self.osd = None;
                dirty = true;
            }
        }

        if let Some((_, _, expires)) = &self.toast {
            if Instant::now() >= *expires {
                self.toast = None;
                dirty = true;
            }
        }

        dirty
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key_lower = event.keystroke.key.to_lowercase();
        let key = key_lower.as_str();
        let ctrl = event.keystroke.modifiers.control;
        let shift = event.keystroke.modifiers.shift;
        self.last_mouse_move_at = Instant::now();
        self.controls_hidden = false;

        if let Some(target) = self.active_input {
            if key == "escape" {
                self.active_input = None;
                self.input_select_all = false;
                cx.notify();
                return;
            }
            if key == "enter" {
                self.active_input = None;
                self.input_select_all = false;
                if matches!(target, TextFieldTarget::CustomDomain)
                    || self.drawer == ActiveDrawer::Settings
                {
                    self.sync_input_to_config(target);
                } else {
                    self.connect_remote();
                }
                cx.notify();
                return;
            }
            // Match both Latin and Ukrainian/Cyrillic layouts for Ctrl+A/C/X/V.
            if ctrl && matches!(key, "a" | "ф") {
                self.input_select_all = !self.field_ref(target).is_empty();
                cx.notify();
                return;
            }
            if ctrl && matches!(key, "c" | "с") {
                let text = self.field_ref(target).to_string();
                if !text.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                return;
            }
            if ctrl && matches!(key, "x" | "ч") {
                let text = self.field_ref(target).to_string();
                if !text.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.field_mut(target).clear();
                    self.input_select_all = false;
                    self.sync_input_to_config(target);
                    cx.notify();
                }
                return;
            }
            if key == "backspace" || key == "delete" {
                if self.input_select_all {
                    self.field_mut(target).clear();
                    self.input_select_all = false;
                } else {
                    self.field_mut(target).pop();
                }
                self.sync_input_to_config(target);
                cx.notify();
                return;
            }
            if ctrl && matches!(key, "v" | "м") {
                if let Some(item) = cx.read_from_clipboard() {
                    if let Some(text) = item.text() {
                        if self.input_select_all {
                            self.field_mut(target).clear();
                            self.input_select_all = false;
                        }
                        self.field_mut(target).push_str(text.trim());
                        self.sync_input_to_config(target);
                        cx.notify();
                    }
                }
                return;
            }
            if !ctrl && !event.keystroke.modifiers.alt {
                if let Some(ch) = &event.keystroke.key_char {
                    if self.input_select_all {
                        self.field_mut(target).clear();
                        self.input_select_all = false;
                    }
                    self.field_mut(target).push_str(ch);
                    self.sync_input_to_config(target);
                    cx.notify();
                    return;
                }
            }
            return;
        }

        if key == "escape" && self.drawer != ActiveDrawer::None {
            self.drawer = ActiveDrawer::None;
            cx.notify();
            return;
        }

        match key {
            "space" | "k" | "л" => {
                if self.authenticated && self.room_state.mode == RoomMode::Cinema {
                    let action = if self.room_state.is_playing {
                        PlaybackAction::Pause
                    } else {
                        PlaybackAction::Play
                    };
                    self.send_control(action, self.current_target_time());
                    self.flash_osd(if self.room_state.is_playing {
                        self.t("Paused", "Пауза")
                    } else {
                        self.t("Playing", "Відтворення")
                    });
                }
            }
            "left" => {
                let delta = if ctrl {
                    60.0
                } else if shift {
                    30.0
                } else {
                    5.0
                };
                self.send_control(
                    PlaybackAction::Seek,
                    (self.current_target_time() - delta).max(0.0),
                );
            }
            "right" => {
                let delta = if ctrl {
                    60.0
                } else if shift {
                    30.0
                } else {
                    5.0
                };
                self.send_control(PlaybackAction::Seek, self.current_target_time() + delta);
                self.flash_osd(format!("{}{:.0}s", if delta > 0.0 { "+" } else { "" }, delta));
            }
            "j" | "о" => {
                if self.authenticated && self.room_state.mode == RoomMode::Cinema {
                    self.send_control(
                        PlaybackAction::Seek,
                        (self.current_target_time() - 10.0).max(0.0),
                    );
                    self.flash_osd("-10s");
                }
            }
            "l" | "д" => {
                if self.authenticated && self.room_state.mode == RoomMode::Cinema {
                    self.send_control(PlaybackAction::Seek, self.current_target_time() + 10.0);
                    self.flash_osd("+10s");
                }
            }
            "up" => {
                self.config.volume = (self.config.volume + 5.0).clamp(0.0, 100.0);
                self.config.muted = false;
                self.config.save();
                self.mpv.set_volume(self.effective_volume());
                self.flash_osd(format!("{}%", self.config.volume.round() as u32));
            }
            "down" => {
                self.config.volume = (self.config.volume - 5.0).clamp(0.0, 100.0);
                self.config.save();
                self.mpv.set_volume(self.effective_volume());
                self.flash_osd(format!("{}%", self.config.volume.round() as u32));
            }
            "m" | "ь" => {
                self.config.muted = !self.config.muted;
                self.config.save();
                self.mpv.set_volume(self.effective_volume());
                self.flash_osd(if self.config.muted {
                    self.t("Muted", "Без звуку")
                } else {
                    self.t("Unmuted", "Звук увімк.")
                });
            }
            "f" | "а" => {
                self.is_fullscreen = !self.is_fullscreen;
                window.toggle_fullscreen();
                self.flash_osd(if self.is_fullscreen {
                    self.t("Fullscreen", "Повний екран")
                } else {
                    self.t("Windowed", "Віконний режим")
                });
            }
            "h" | "р" => {
                self.toggle_drawer(ActiveDrawer::Hud);
            }
            _ => {}
        }
        cx.notify();
    }

    fn field_ref(&self, target: TextFieldTarget) -> &str {
        match target {
            TextFieldTarget::Url => &self.url_input,
            TextFieldTarget::Pin => &self.pin_input,
            TextFieldTarget::Name => &self.name_input,
            TextFieldTarget::CustomDomain => &self.custom_domain_input,
        }
    }

    fn field_mut(&mut self, target: TextFieldTarget) -> &mut String {
        match target {
            TextFieldTarget::Url => &mut self.url_input,
            TextFieldTarget::Pin => &mut self.pin_input,
            TextFieldTarget::Name => &mut self.name_input,
            TextFieldTarget::CustomDomain => &mut self.custom_domain_input,
        }
    }

    fn sync_input_to_config(&mut self, target: TextFieldTarget) {
        match target {
            TextFieldTarget::CustomDomain => {
                self.config.custom_domain = self.custom_domain_input.clone();
                self.config.save();
            }
            TextFieldTarget::Name if self.drawer == ActiveDrawer::Settings => {
                let trimmed = self.name_input.trim();
                self.config.display_name = if trimmed.is_empty() {
                    "Desktop".to_string()
                } else {
                    trimmed.to_string()
                };
                self.config.save();
            }
            _ => {}
        }
    }

    fn is_host(&self) -> bool {
        !self.is_remote_viewer && self.role == AuthRole::Host
    }

    /// Pixel-matched top bar mirroring CineCast React `TopBar.tsx` with Lucide SVG icons.
    fn render_topbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent();
        let is_host = self.is_host();
        let server_online = if self.is_remote_viewer {
            self.authenticated
        } else {
            self.host_info.is_some() && self.authenticated
        };
        let dot_color = if server_online {
            STATUS_OK
        } else {
            STATUS_WARN
        };
        let role_label = if is_host {
            self.t("HOST", "ХОСТ")
        } else {
            self.t("VIEWER", "ГЛЯДАЧ")
        };
        let tunnel_active = matches!(self.host_tunnel, TunnelStatus::Active { .. });
        let room_pin = self.host_info.as_ref().map(|i| i.room_pin.clone());
        let cinema_active = self.room_state.mode == RoomMode::Cinema;
        let screen_active = self.room_state.mode == RoomMode::Screen;

        let mut left = div()
            .flex()
            .items_center()
            .gap(px(9.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(c(dot_color)))
                    .child(
                        div()
                            .text_sm()
                            .text_color(c(TEXT_PRIMARY))
                            .child("CineCast"),
                    )
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(c(BORDER))
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .child(role_label),
                    ),
            )
            .child(div().w(px(1.0)).h(px(16.0)).bg(c(BORDER)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .p(px(2.0))
                    .rounded(px(5.0))
                    .bg(c(BG))
                    .border_1()
                    .border_color(c(BORDER))
                    .child(
                        div()
                            .id("mode-cinema")
                            .px(px(9.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .text_xs()
                            .bg(c(if cinema_active { ELEVATED } else { BG }))
                            .text_color(c(if cinema_active {
                                TEXT_PRIMARY
                            } else {
                                TEXT_SECONDARY
                            }))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.is_host() {
                                    if this.room_state.mode != RoomMode::Cinema
                                        || this.host_screen_active
                                        || this.host_screen_starting
                                    {
                                        this.host_screen_starting = false;
                                        this.host_screen_active = false;
                                        this.host_screen_label = None;
                                        this.viewer_screen_loaded = false;
                                        this.mpv.stop();
                                        this.loaded_revision = 0;
                                    }
                                    if let Some(host) = &this.host {
                                        host.send(HostCommand::SetMode(RoomMode::Cinema));
                                    }
                                    cx.notify();
                                }
                            }))
                            .child(icon(
                                "icons/film.svg",
                                13.0,
                                if cinema_active {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_SECONDARY
                                },
                            ))
                            .child(self.t("Cinema", "Кіно")),
                    )
                    .child(
                        div()
                            .id("mode-screen")
                            .px(px(9.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .text_xs()
                            .bg(c(if screen_active { ELEVATED } else { BG }))
                            .text_color(c(if screen_active {
                                TEXT_PRIMARY
                            } else {
                                TEXT_SECONDARY
                            }))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.is_host() {
                                    if let Some(host) = &this.host {
                                        host.send(HostCommand::SetMode(RoomMode::Screen));
                                    }
                                    cx.notify();
                                }
                            }))
                            .child(icon(
                                "icons/monitor-up.svg",
                                13.0,
                                if screen_active {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_SECONDARY
                                },
                            ))
                            .child(self.t("Screen Share", "Екран")),
                    ),
            );

        if is_host && cinema_active {
            left = left.child(
                div()
                    .id("topbar-open-file")
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(BORDER))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_xs()
                    .text_color(c(TEXT_SECONDARY))
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(BORDER_ACTIVE)).text_color(c(TEXT_PRIMARY)))
                    .on_click(cx.listener(|this, _, _, _| {
                        this.spawn_movie_picker();
                    }))
                    .child(icon("icons/folder-open.svg", 13.0, TEXT_SECONDARY))
                    .child(self.t("Open file", "Відкрити файл")),
            );
        }

        if let Some(title) = &self.room_state.media_title {
            left = left.child(
                div()
                    .text_xs()
                    .text_color(c(TEXT_SECONDARY))
                    .max_w(px(260.0))
                    .truncate()
                    .child(title.clone()),
            );
        }

        let mut right = div().flex().items_center().gap(px(6.0));

        if self.is_remote_viewer {
            right = right.child(
                div()
                    .id("topbar-leave")
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(STATUS_ERR))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_xs()
                    .text_color(c(STATUS_ERR))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reconnect_local_host();
                        cx.notify();
                    }))
                    .child(icon("icons/log-out.svg", 13.0, STATUS_ERR))
                    .child(self.t("Leave", "Вийти")),
            );
        } else {
            let join_active = self.drawer == ActiveDrawer::Join;
            right = right.child(
                div()
                    .id("topbar-join")
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if join_active { accent.primary } else { BORDER }))
                    .bg(c(if join_active { ELEVATED } else { SURFACE }))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_xs()
                    .text_color(c(if join_active { accent.primary } else { TEXT_SECONDARY }))
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(BORDER_ACTIVE)).text_color(c(TEXT_PRIMARY)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_drawer(ActiveDrawer::Join);
                        cx.notify();
                    }))
                    .child(icon(
                        "icons/log-in.svg",
                        13.0,
                        if join_active { accent.primary } else { TEXT_SECONDARY },
                    ))
                    .child(self.t("Join", "Вхід")),
            );

            let share_active = self.drawer == ActiveDrawer::Share || tunnel_active;
            let copy_label = match room_pin {
                Some(pin) => format!("{}  {pin}", self.t("Copy Link", "Посилання")),
                None => self.t("Copy Link", "Посилання").to_string(),
            };
            right = right.child(
                div()
                    .id("topbar-share")
                    .px(px(9.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if share_active { accent.primary } else { BORDER }))
                    .bg(c(if share_active { ELEVATED } else { SURFACE }))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_xs()
                    .text_color(c(if share_active { accent.primary } else { TEXT_PRIMARY }))
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(accent.primary)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_drawer(ActiveDrawer::Share);
                        cx.notify();
                    }))
                    .child(icon(
                        "icons/link-2.svg",
                        13.0,
                        if share_active { accent.primary } else { TEXT_SECONDARY },
                    ))
                    .child(copy_label),
            );
        }

        if let Some(upd) = self.available_update.clone() {
            let downloading = self.update_downloading;
            // Smooth continuous ping-pong easing at 60fps driven by elapsed wall-clock time.
            let phase = (self.update_anim_start.elapsed().as_secs_f32() * 1.1) % 2.0;
            let tri = if phase <= 1.0 { phase } else { 2.0 - phase };
            let eased = tri * tri * (3.0 - 2.0 * tri);
            let bar_pos = eased * 0.62;
            let label = if downloading {
                self.t("Updating", "Оновлення").to_string()
            } else {
                format!("Update {}", upd.version)
            };
            right = right.child(
                div()
                    .id("topbar-update")
                    .relative()
                    .overflow_hidden()
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(accent.primary))
                    .bg(c(if downloading { ELEVATED } else { accent.primary }))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_xs()
                    .text_color(c(if downloading { TEXT_PRIMARY } else { BG }))
                    .cursor_pointer()
                    .when(downloading, |btn| {
                        btn.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left(gpui::relative(bar_pos))
                                .h(px(2.0))
                                .w(gpui::relative(0.38))
                                .bg(c(accent.primary)),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.update_downloading {
                            crate::core::updater::spawn_download_and_install(
                                upd.clone(),
                                this.update_tx.clone(),
                            );
                            cx.notify();
                        }
                    }))
                    .child(label),
            );
        }

        let hud_active = self.drawer == ActiveDrawer::Hud;
        let sync_dot_color = match self.last_sync_status {
            SyncStatus::Synced => STATUS_OK,
            SyncStatus::SoftSync | SyncStatus::Buffering => STATUS_WARN,
            SyncStatus::Drift => STATUS_ERR,
        };
        let settings_active = self.drawer == ActiveDrawer::Settings;
        right = right
            .child(
                div()
                    .id("topbar-hud")
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if hud_active { accent.primary } else { BORDER }))
                    .bg(c(if hud_active { ELEVATED } else { SURFACE }))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_xs()
                    .text_color(c(if hud_active { accent.primary } else { TEXT_SECONDARY }))
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(BORDER_ACTIVE)).text_color(c(TEXT_PRIMARY)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_drawer(ActiveDrawer::Hud);
                        cx.notify();
                    }))
                    .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(c(sync_dot_color)))
                    .child("HUD"),
            )
            .child(
                div()
                    .id("topbar-lang")
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(BORDER))
                    .text_xs()
                    .text_color(c(TEXT_SECONDARY))
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(BORDER_ACTIVE)).text_color(c(TEXT_PRIMARY)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.config.lang = this.config.lang.toggle();
                        this.config.save();
                        cx.notify();
                    }))
                    .child(self.config.lang.code()),
            )
            .child(
                div()
                    .id("topbar-settings")
                    .w(px(26.0))
                    .h(px(24.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if settings_active {
                        accent.primary
                    } else {
                        BORDER
                    }))
                    .bg(c(if settings_active { ELEVATED } else { SURFACE }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(BORDER_ACTIVE)).bg(c(HOVER)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_drawer(ActiveDrawer::Settings);
                        cx.notify();
                    }))
                    .child(icon(
                        "icons/settings.svg",
                        13.0,
                        if settings_active {
                            accent.primary
                        } else {
                            TEXT_SECONDARY
                        },
                    )),
            )
            .child(div().w(px(1.0)).h(px(16.0)).bg(c(BORDER)))
            .child(
                div()
                    .id("win-min")
                    .w(px(26.0))
                    .h(px(24.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(HOVER)))
                    .window_control_area(WindowControlArea::Min)
                    .child(icon("icons/minus.svg", 13.0, TEXT_SECONDARY)),
            )
            .child(
                div()
                    .id("win-max")
                    .w(px(26.0))
                    .h(px(24.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(HOVER)))
                    .window_control_area(WindowControlArea::Max)
                    .child(icon("icons/square.svg", 11.0, TEXT_SECONDARY)),
            )
            .child(
                div()
                    .id("win-close")
                    .w(px(26.0))
                    .h(px(24.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(STATUS_ERR)))
                    .window_control_area(WindowControlArea::Close)
                    .child(icon("icons/x.svg", 13.0, TEXT_SECONDARY)),
            );

        div()
            .h(px(TOPBAR_HEIGHT))
            .w_full()
            .bg(c(SURFACE))
            .border_b_1()
            .border_color(c(BORDER))
            .px(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(left)
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(right)
    }

    fn seek_ratio_from_x(&self, x: f32, window: &Window) -> f64 {
        let total_w = (f32::from(window.viewport_size().width) - 28.0).max(1.0);
        let clamped = (x - 14.0).clamp(0.0, total_w);
        (clamped / total_w) as f64
    }

    fn volume_ratio_from_x(&self, x: f32, window: &Window) -> f32 {
        // Right cluster: 14px pad + FS(26) + gap(10) + CC(26) + gap(10) + Pct(30) + gap(7) + bar(86)
        let win_w = f32::from(window.viewport_size().width);
        let bar_right = win_w - 14.0 - 26.0 - 10.0 - 26.0 - 10.0 - 30.0 - 7.0;
        let bar_left = bar_right - 86.0;
        ((x - bar_left) / 86.0).clamp(0.0, 1.0)
    }

    fn handle_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.last_mouse_move_at = Instant::now();
        if self.controls_hidden {
            self.controls_hidden = false;
            cx.notify();
        }
        // Update floating hover timecode preview when pointer is near the bottom timeline bar.
        let vp = window.viewport_size();
        let in_timeline_band = self.room_state.mode == RoomMode::Cinema
            && self.mpv.snapshot.duration > 0.0
            && f32::from(ev.position.y) >= f32::from(vp.height) - TRANSPORT_HEIGHT - 8.0
            && f32::from(ev.position.y) <= f32::from(vp.height) - TRANSPORT_HEIGHT + 22.0;
        if in_timeline_band {
            let ratio = self.seek_ratio_from_x(f32::from(ev.position.x), window) as f32;
            if self.hover_timeline_ratio != Some(ratio) {
                self.hover_timeline_ratio = Some(ratio);
                cx.notify();
            }
        } else if self.hover_timeline_ratio.take().is_some() {
            cx.notify();
        }
        if self.dragging_timeline {
            let d = self.mpv.snapshot.duration;
            if d > 0.0 {
                self.scrub_time = d * self.seek_ratio_from_x(f32::from(ev.position.x), window);
                cx.notify();
            }
        } else if self.dragging_volume {
            let ratio = self.volume_ratio_from_x(f32::from(ev.position.x), window);
            self.config.volume = (ratio * 100.0).round();
            self.config.muted = self.config.volume <= 0.0;
            self.mpv.set_volume(self.effective_volume());
            cx.notify();
        }
    }

    fn handle_mouse_up(
        &mut self,
        _ev: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.last_mouse_move_at = Instant::now();
        self.controls_hidden = false;
        if self.dragging_timeline {
            self.dragging_timeline = false;
            let seek_to = self.scrub_time;
            self.sync_engine
                .suppress_remote_echo(Duration::from_millis(700));
            self.send_control(PlaybackAction::Seek, seek_to);
            cx.notify();
        }
        if self.dragging_volume {
            self.dragging_volume = false;
            self.config.save();
            cx.notify();
        }
    }

    /// Pixel-matched bottom transport bar with Lucide SVG icons, amber scrubber knob, and draggable volume/timeline sliders.
    fn render_transport(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent();
        let target = if self.dragging_timeline {
            self.scrub_time
        } else {
            self.current_target_time()
        };
        let dur = self.mpv.snapshot.duration.max(0.0);
        let played = if dur > 0.0 {
            (target / dur).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let buffered = if dur > 0.0 {
            ((target + self.mpv.snapshot.cache_duration) / dur).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let vol_ratio = if self.config.muted {
            0.0
        } else {
            (self.config.volume / 100.0).clamp(0.0, 1.0)
        };
        let tracks_active = self.drawer == ActiveDrawer::Tracks;

        // Screen Share mode uses a clean LIVE bar instead of Cinema timeline/play-pause controls.
        if self.room_state.mode == RoomMode::Screen {
            let is_host = self.is_host();
            let live_active = self.host_screen_active || self.mpv.is_active();
            let live_label = self
                .host_screen_label
                .clone()
                .unwrap_or_else(|| format!("{}p · {}fps · {} Mbps", self.screen_height, self.screen_fps, self.screen_bitrate_mbps));
            return div()
                .h(px(44.0))
                .w_full()
                .bg(c(SURFACE))
                .border_t_1()
                .border_color(c(BORDER))
                .px(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(4.0))
                                .border_1()
                                .border_color(c(BORDER))
                                .bg(c(BG))
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .w(px(6.0))
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(c(if live_active {
                                            STATUS_ERR
                                        } else if self.host_screen_starting {
                                            accent.primary
                                        } else {
                                            TEXT_MUTED
                                        })),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(if live_active {
                                            "LIVE".to_string()
                                        } else if self.host_screen_starting {
                                            format!(
                                                "{}{}",
                                                self.t("STARTING", "ЗАПУСК"),
                                                self.anim_dots()
                                            )
                                        } else {
                                            "READY".to_string()
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(TEXT_SECONDARY))
                                .child(live_label),
                        )
                        .when(is_host && live_active, |row| {
                            row.child(
                                div()
                                    .id("live-bar-stop-screen")
                                    .px(px(10.0))
                                    .py(px(3.0))
                                    .rounded(px(4.0))
                                    .bg(c(STATUS_ERR))
                                    .text_xs()
                                    .text_color(c(TEXT_PRIMARY))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, _| {
                                        if let Some(host) = &this.host {
                                            host.send(HostCommand::StopScreen);
                                        }
                                    }))
                                    .child(self.t("Stop", "Стоп")),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("live-btn-mute")
                                        .w(px(24.0))
                                        .h(px(24.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(c(HOVER)))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.config.muted = !this.config.muted;
                                            this.mpv.set_volume(this.effective_volume());
                                            cx.notify();
                                        }))
                                        .child(icon(
                                            if self.config.muted || self.config.volume <= 0.0 {
                                                "icons/volume-x.svg"
                                            } else {
                                                "icons/volume-2.svg"
                                            },
                                            15.0,
                                            TEXT_SECONDARY,
                                        )),
                                )
                                .child(
                                    div()
                                        .w(px(32.0))
                                        .text_xs()
                                        .text_color(c(TEXT_SECONDARY))
                                        .child(format!(
                                            "{}%",
                                            if self.config.muted {
                                                0
                                            } else {
                                                self.config.volume.round() as u32
                                            }
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .id("live-btn-fullscreen")
                                .w(px(26.0))
                                .h(px(24.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(c(HOVER)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.is_fullscreen = !this.is_fullscreen;
                                    window.toggle_fullscreen();
                                    cx.notify();
                                }))
                                .child(icon(
                                    if self.is_fullscreen {
                                        "icons/minimize.svg"
                                    } else {
                                        "icons/maximize.svg"
                                    },
                                    14.0,
                                    TEXT_SECONDARY,
                                )),
                        ),
                );
        }

        div()
            .h(px(TRANSPORT_HEIGHT))
            .w_full()
            .bg(c(SURFACE))
            .border_t_1()
            .border_color(c(BORDER))
            .px(px(14.0))
            .pt(px(8.0))
            .pb(px(9.0))
            .flex()
            .flex_col()
            .justify_between()
            // Interactive timeline scrubber with hover preview, thicker active bar, and buffering shimmer
            .child({
                let hover_ratio = self.hover_timeline_ratio;
                let track_h = if hover_ratio.is_some() || self.dragging_timeline {
                    6.0
                } else {
                    4.0
                };
                let is_buffering = self.mpv.is_active()
                    && self.room_state.is_playing
                    && self.mpv.snapshot.cache_duration < 0.5;
                let show_shimmer = is_buffering;
                let shimmer_left = ((self.anim_tick % 10) as f32) * 0.08;
                div()
                    .id("timeline-bar")
                    .relative()
                    .w_full()
                    .h(px(14.0))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .when_some(hover_ratio, |bar, hr| {
                        let preview = format_timecode(dur * (hr as f64));
                        bar.child(
                            div()
                                .absolute()
                                .top(px(-22.0))
                                .left(gpui::relative(hr.clamp(0.03, 0.94)))
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .border_1()
                                .border_color(c(BORDER_ACTIVE))
                                .bg(c(ELEVATED))
                                .text_xs()
                                .text_color(c(TEXT_PRIMARY))
                                .child(preview),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            let d = this.mpv.snapshot.duration;
                            if d > 0.0 {
                                this.dragging_timeline = true;
                                this.scrub_time =
                                    d * this.seek_ratio_from_x(f32::from(ev.position.x), window);
                                cx.notify();
                            }
                        }),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(track_h))
                            .rounded_full()
                            .bg(c(ELEVATED))
                            .relative()
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(c(BORDER_ACTIVE))
                                    .w(gpui::relative(buffered as f32)),
                            )
                            .when(show_shimmer, |track| {
                                track.child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left(gpui::relative(shimmer_left))
                                        .h_full()
                                        .w(gpui::relative(0.25))
                                        .rounded_full()
                                        .bg(c(accent.hover)),
                                )
                            })
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .h_full()
                                    .rounded_full()
                                    .bg(c(accent.primary))
                                    .w(gpui::relative(played as f32)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top(px((track_h - 10.0) / 2.0))
                                    .left(gpui::relative(played as f32))
                                    .ml(px(-5.0))
                                    .w(px(10.0))
                                    .h(px(10.0))
                                    .rounded_full()
                                    .bg(c(accent.primary)),
                            ),
                    )
            })
            // Control icons row
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("btn-play")
                                    .w(px(28.0))
                                    .h(px(26.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(c(HOVER)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = if this.room_state.is_playing {
                                            PlaybackAction::Pause
                                        } else {
                                            PlaybackAction::Play
                                        };
                                        this.send_control(next, this.current_target_time());
                                        cx.notify();
                                    }))
                                    .child(icon(
                                        if self.room_state.is_playing {
                                            "icons/pause.svg"
                                        } else {
                                            "icons/play.svg"
                                        },
                                        16.0,
                                        TEXT_PRIMARY,
                                    )),
                            )
                            .child(
                                div()
                                    .id("btn-back10")
                                    .w(px(26.0))
                                    .h(px(24.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(c(HOVER)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_control(
                                            PlaybackAction::Seek,
                                            (this.current_target_time() - 10.0).max(0.0),
                                        );
                                        cx.notify();
                                    }))
                                    .child(icon("icons/rotate-ccw.svg", 14.0, TEXT_SECONDARY)),
                            )
                            .child(
                                div()
                                    .id("btn-fwd10")
                                    .w(px(26.0))
                                    .h(px(24.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(c(HOVER)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_control(
                                            PlaybackAction::Seek,
                                            this.current_target_time() + 10.0,
                                        );
                                        cx.notify();
                                    }))
                                    .child(icon("icons/rotate-cw.svg", 14.0, TEXT_SECONDARY)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .pl(px(4.0))
                                    .text_xs()
                                    .child(
                                        div()
                                            .text_color(c(TEXT_PRIMARY))
                                            .child(format_timecode(target)),
                                    )
                                    .child(div().text_color(c(TEXT_MUTED)).child("/"))
                                    .child(
                                        div()
                                            .text_color(c(TEXT_SECONDARY))
                                            .child(format_timecode(dur)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            // Volume mute icon + clickable amber slider + knob + %
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.0))
                                    .child(
                                        div()
                                            .id("btn-mute")
                                            .w(px(24.0))
                                            .h(px(24.0))
                                            .rounded(px(4.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(c(HOVER)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.config.muted = !this.config.muted;
                                                this.config.save();
                                                this.mpv.set_volume(this.effective_volume());
                                                cx.notify();
                                            }))
                                            .child(icon(
                                                if self.config.muted {
                                                    "icons/volume-x.svg"
                                                } else {
                                                    "icons/volume-2.svg"
                                                },
                                                15.0,
                                                if self.config.muted {
                                                    accent.primary
                                                } else {
                                                    TEXT_SECONDARY
                                                },
                                            )),
                                    )
                                    .child(
                                        div()
                                            .id("volume-bar")
                                            .w(px(86.0))
                                            .h(px(14.0))
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(
                                                    |this, ev: &MouseDownEvent, window, cx| {
                                                        this.dragging_volume = true;
                                                        let ratio = this.volume_ratio_from_x(
                                                            f32::from(ev.position.x),
                                                            window,
                                                        );
                                                        this.config.volume =
                                                            (ratio * 100.0).round();
                                                        this.config.muted =
                                                            this.config.volume <= 0.0;
                                                        this.mpv
                                                            .set_volume(this.effective_volume());
                                                        cx.notify();
                                                    },
                                                ),
                                            )
                                            .child(
                                                div()
                                                    .w_full()
                                                    .h(px(4.0))
                                                    .rounded_full()
                                                    .bg(c(ELEVATED))
                                                    .relative()
                                                    .child(
                                                        div()
                                                            .h_full()
                                                            .rounded_full()
                                                            .bg(c(accent.primary))
                                                            .w(gpui::relative(vol_ratio)),
                                                    )
                                                    .child(
                                                        div()
                                                            .absolute()
                                                            .top(px(-3.0))
                                                            .left(gpui::relative(vol_ratio))
                                                            .ml(px(-5.0))
                                                            .w(px(10.0))
                                                            .h(px(10.0))
                                                            .rounded_full()
                                                            .bg(c(accent.primary)),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w(px(30.0))
                                            .text_xs()
                                            .text_color(c(TEXT_SECONDARY))
                                            .child(format!(
                                                "{}%",
                                                if self.config.muted {
                                                    0
                                                } else {
                                                    self.config.volume.round() as u32
                                                }
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .id("btn-tracks")
                                    .w(px(26.0))
                                    .h(px(24.0))
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(c(if tracks_active { accent.primary } else { SURFACE }))
                                    .bg(c(if tracks_active { ELEVATED } else { SURFACE }))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(c(HOVER)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_drawer(ActiveDrawer::Tracks);
                                        cx.notify();
                                    }))
                                    .child(icon(
                                        "icons/subtitles.svg",
                                        15.0,
                                        if tracks_active {
                                            accent.primary
                                        } else {
                                            TEXT_SECONDARY
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .id("btn-fs")
                                    .w(px(26.0))
                                    .h(px(24.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(c(HOVER)))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.is_fullscreen = !this.is_fullscreen;
                                        window.toggle_fullscreen();
                                        cx.notify();
                                    }))
                                    .child(icon(
                                        if self.is_fullscreen {
                                            "icons/minimize.svg"
                                        } else {
                                            "icons/maximize.svg"
                                        },
                                        15.0,
                                        TEXT_SECONDARY,
                                    )),
                            ),
                    ),
            )
    }

    fn render_input_box(
        &self,
        id: &'static str,
        label: &str,
        value: &str,
        placeholder: &str,
        target: TextFieldTarget,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let accent = self.accent();
        let focused = self.active_input == Some(target);
        let selected_all = focused && self.input_select_all && !value.is_empty();
        let display = if value.is_empty() {
            placeholder.to_string()
        } else if focused && !selected_all {
            format!("{value}|")
        } else {
            value.to_string()
        };

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .child(label.to_string()),
            )
            .child(
                div()
                    .id(id)
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if focused { accent.primary } else { BORDER }))
                    .bg(c(if selected_all { accent.soft } else { BG }))
                    .text_xs()
                    .text_color(c(if value.is_empty() {
                        TEXT_MUTED
                    } else if selected_all {
                        accent.primary
                    } else {
                        TEXT_PRIMARY
                    }))
                    .truncate()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.active_input = Some(target);
                        this.input_select_all = false;
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }))
                    .child(display),
            )
    }

    fn render_drawer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, body) = match self.drawer {
            ActiveDrawer::Share => (
                self.t("Share Room", "Поділитися кімнатою"),
                self.render_share_panel(cx).into_any_element(),
            ),
            ActiveDrawer::Join => (
                self.t("Join Room", "Увійти в кімнату"),
                self.render_join_panel(cx).into_any_element(),
            ),
            ActiveDrawer::Hud => (
                self.t("Room Telemetry", "Телеметрія кімнати"),
                self.render_hud_panel().into_any_element(),
            ),
            ActiveDrawer::Tracks => (
                self.t("Audio & Subtitles", "Аудіо та субтитри"),
                self.render_tracks_panel(cx).into_any_element(),
            ),
            ActiveDrawer::Settings => (
                self.t("Settings", "Налаштування"),
                self.render_settings_panel(cx).into_any_element(),
            ),
            ActiveDrawer::None => ("", div().into_any_element()),
        };

        div()
            .w(px(DRAWER_WIDTH))
            .h_full()
            .min_h_0()
            .bg(c(SURFACE))
            .border_l_1()
            .border_color(c(BORDER))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(12.0))
                    .py(px(10.0))
                    .border_b_1()
                    .border_color(c(BORDER))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_xs().text_color(c(TEXT_PRIMARY)).child(title))
                    .child(
                        div()
                            .id("drawer-close")
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(c(HOVER)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.drawer = ActiveDrawer::None;
                                cx.notify();
                            }))
                            .child(icon("icons/x.svg", 13.0, TEXT_SECONDARY)),
                    ),
            )
            .child(
                div()
                    .id("drawer-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(body),
            )
    }

    fn render_share_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent();
        let Some(info) = self.host_info.clone() else {
            return div()
                .text_xs()
                .text_color(c(TEXT_MUTED))
                .child(self.t("Starting host server...", "Запуск сервера хоста..."));
        };

        let network_links = info.network_links.clone();
        let tunnel_active = matches!(self.host_tunnel, TunnelStatus::Active { .. });
        let tunnel_url = match &self.host_tunnel {
            TunnelStatus::Active { url } => Some(format!(
                "{}/?key={}",
                url.trim_end_matches('/'),
                info.room_key
            )),
            _ => None,
        };
        let tunnel_btn_label = match &self.host_tunnel {
            TunnelStatus::Active { .. } => {
                self.t("Stop Tunnel", "Зупинити тунель").to_string()
            }
            TunnelStatus::Starting => format!(
                "{}{}",
                self.t("Starting tunnel", "Запуск тунелю"),
                self.anim_dots()
            ),
            _ => self.t("Start Public Tunnel", "Публічний тунель").to_string(),
        };
        let host_only = self.room_state.host_only_control;

        let mut panel = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(BORDER))
                    .bg(c(BG))
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_MUTED))
                            .child(self.t("Room PIN", "PIN кімнати")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(c(accent.primary))
                            .child(info.room_pin.clone()),
                    ),
            )
            .when_some(self.config.normalized_custom_domain(), |panel, base| {
                let custom_url = format!("{base}/?key={}", info.room_key);
                let host_label = base
                    .trim_start_matches("https://")
                    .trim_start_matches("http://")
                    .to_string();
                panel.child(
                    div()
                        .id("share-copy-custom-domain")
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(c(accent.primary))
                        .bg(c(accent.soft))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .text_xs()
                        .cursor_pointer()
                        .hover(|s| s.border_color(c(accent.hover)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(custom_url.clone()));
                            let msg = this
                                .t(
                                    "Custom domain link copied",
                                    "Посилання власного домену скопійовано",
                                )
                                .to_string();
                            this.status_text = msg.clone();
                            this.show_toast(msg);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .text_color(c(accent.primary))
                                .child(self.t("Custom Domain", "Власний домен")),
                        )
                        .child(
                            div()
                                .text_color(c(TEXT_PRIMARY))
                                .truncate()
                                .child(host_label),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_MUTED))
                            .child(self.t("Direct / VPN / Porthole", "Прямі / VPN / Porthole")),
                    )
                    .child(
                        div()
                            .id("share-refresh-links")
                            .text_xs()
                            .text_color(c(accent.primary))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(info) = &mut this.host_info {
                                    info.network_links =
                                        cinecast_server::discover_network_links(
                                            info.port,
                                            &info.room_key,
                                        );
                                    info.lan_urls = info
                                        .network_links
                                        .iter()
                                        .map(|l| l.url.clone())
                                        .collect();
                                }
                                cx.notify();
                            }))
                            .child(self.t("Refresh", "Оновити")),
                    ),
            )
            .children(network_links.into_iter().enumerate().map(|(idx, link)| {
                let copy_url = link.url.clone();
                let label = link.label.clone();
                let label_msg = label.clone();
                let ip = link.ip.clone();
                let is_mesh = link.is_mesh;
                div()
                    .id(("share-copy-net", idx))
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if is_mesh { accent.primary } else { BORDER_ACTIVE }))
                    .bg(c(ELEVATED))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .text_xs()
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(accent.primary)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy_url.clone()));
                        let msg = if this.config.lang == crate::core::i18n::Lang::Uk {
                            format!("{label_msg} скопійовано")
                        } else {
                            format!("{label_msg} link copied")
                        };
                        this.status_text = msg.clone();
                        this.show_toast(msg);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_color(c(if is_mesh { accent.primary } else { TEXT_PRIMARY }))
                            .child(label),
                    )
                    .child(div().text_color(c(TEXT_SECONDARY)).child(ip))
            }))
            .child(
                div()
                    .id("share-tunnel-toggle")
                    .py(px(7.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if tunnel_active {
                        STATUS_OK
                    } else {
                        BORDER_ACTIVE
                    }))
                    .bg(c(ELEVATED))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(c(TEXT_PRIMARY))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(HOVER)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(host) = &this.host {
                            if matches!(
                                this.host_tunnel,
                                TunnelStatus::Active { .. } | TunnelStatus::Starting
                            ) {
                                host.send(HostCommand::StopTunnel);
                            } else {
                                host.send(HostCommand::StartTunnel);
                            }
                        }
                        cx.notify();
                    }))
                    .child(tunnel_btn_label),
            );

        if let TunnelStatus::Error { message } = &self.host_tunnel {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(c(STATUS_ERR))
                    .child(message.clone()),
            );
        }

        if let Some(t_url) = tunnel_url {
            panel = panel.child(
                div()
                    .id("share-copy-tunnel")
                    .py(px(7.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(accent.primary))
                    .bg(c(accent.soft))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(c(accent.primary))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(t_url.clone()));
                        let msg = this
                            .t(
                                "Tunnel link copied to clipboard",
                                "Посилання тунелю скопійовано",
                            )
                            .to_string();
                        this.status_text = msg.clone();
                        this.show_toast(msg);
                        cx.notify();
                    }))
                    .child(self.t("Copy Tunnel Link", "Копіювати тунель-лінк")),
            );
        }

        if let Some(summary) = &self.host_media_summary {
            panel = panel.child(
                div()
                    .pt(px(6.0))
                    .border_t_1()
                    .border_color(c(BORDER))
                    .text_xs()
                    .text_color(c(TEXT_SECONDARY))
                    .child(summary.clone()),
            );
        }

        panel.child(
            div()
                .id("share-policy-toggle")
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(c(BORDER))
                .bg(c(ELEVATED))
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(host) = &this.host {
                        host.send(HostCommand::SetHostOnly(!host_only));
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .text_color(c(TEXT_SECONDARY))
                        .child(self.t("Controls", "Хто керує")),
                )
                .child(
                    div()
                        .text_color(c(if host_only { accent.primary } else { STATUS_OK }))
                        .child(if host_only {
                            self.t("Host only", "Лише хост")
                        } else {
                            self.t("Everyone", "Усі")
                        }),
                ),
        )
    }

    fn render_join_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent();
        let mut recent_list = div().flex().flex_col().gap(px(4.0));
        for (idx, room) in self.config.recent_rooms.iter().enumerate() {
            let url_clone = room.url.clone();
            recent_list = recent_list.child(
                div()
                    .id(SharedString::from(format!("recent-{idx}")))
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(BORDER))
                    .bg(c(ELEVATED))
                    .text_xs()
                    .text_color(c(TEXT_SECONDARY))
                    .truncate()
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(BORDER_ACTIVE)).text_color(c(TEXT_PRIMARY)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.url_input = url_clone.clone();
                        this.connect_remote();
                        cx.notify();
                    }))
                    .child(room.label.clone()),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(self.render_input_box(
                "input-url",
                self.t("Invite URL", "Посилання кімнати"),
                &self.url_input,
                "http://127.0.0.1:38420/?key=...",
                TextFieldTarget::Url,
                cx,
            ))
            .child(self.render_input_box(
                "input-pin",
                self.t("Room PIN (optional)", "PIN (опц.)"),
                &self.pin_input,
                "0000",
                TextFieldTarget::Pin,
                cx,
            ))
            .child(self.render_input_box(
                "input-name",
                self.t("Display Name", "Ваше ім'я"),
                &self.name_input,
                "Desktop",
                TextFieldTarget::Name,
                cx,
            ))
            .child(
                div()
                    .id("join-connect-btn")
                    .py(px(7.0))
                    .rounded(px(4.0))
                    .bg(c(accent.primary))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(c(BG))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(accent.hover)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.active_input = None;
                        this.connect_remote();
                        cx.notify();
                    }))
                    .child(self.t("Connect", "Підключитися")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(c(TEXT_SECONDARY))
                    .child(self.status_text.clone()),
            )
            .child(
                div()
                    .pt(px(6.0))
                    .border_t_1()
                    .border_color(c(BORDER))
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .child(self.t("Recent Rooms", "Останні кімнати")),
            )
            .child(recent_list)
    }

    fn stat_row(&self, key: &str, val: String) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .py(px(4.0))
            .border_b_1()
            .border_color(c(BORDER))
            .child(
                div()
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .child(key.to_string()),
            )
            .child(div().text_xs().text_color(c(TEXT_PRIMARY)).child(val))
    }

    fn render_hud_panel(&self) -> impl IntoElement {
        let mut people = div().flex().flex_col().gap(px(5.0));
        for p in &self.participants {
            let dot = match p.sync_status {
                SyncStatus::Synced => STATUS_OK,
                SyncStatus::SoftSync | SyncStatus::Buffering => STATUS_WARN,
                SyncStatus::Drift => STATUS_ERR,
            };
            let ping = p
                .ping_ms
                .map(|v| format!("{v} ms"))
                .unwrap_or_else(|| "—".into());
            let is_self = self.peer_id.as_deref() == Some(p.id.as_str());
            let label = if is_self {
                format!("{} (you)", p.display_name)
            } else {
                p.display_name.clone()
            };
            people = people.child(
                div()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(BORDER))
                    .bg(c(BG))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(c(dot)))
                            .child(div().text_xs().text_color(c(TEXT_PRIMARY)).child(label)),
                    )
                    .child(div().text_xs().text_color(c(TEXT_SECONDARY)).child(ping)),
            );
        }

        let snap = &self.mpv.snapshot;
        let res = if snap.width > 0 {
            format!("{}x{}", snap.width, snap.height)
        } else {
            "—".into()
        };
        let fps = if snap.fps > 0.0 {
            format!("{:.2} fps", snap.fps)
        } else {
            "—".into()
        };
        let hw = snap.hwdec.clone().unwrap_or_else(|| "sw".into());
        let ping = self
            .sync_engine
            .best_rtt_ms
            .map(|v| format!("{v} ms"))
            .unwrap_or_else(|| "—".into());

        div().flex().flex_col().gap(px(10.0)).child(people).child(
            div()
                .pt(px(6.0))
                .border_t_1()
                .border_color(c(BORDER))
                .flex()
                .flex_col()
                .child(self.stat_row(self.t("Resolution", "Роздільність"), res))
                .child(self.stat_row("FPS", fps))
                .child(self.stat_row(self.t("HW Decode", "GPU декод"), hw))
                .child(self.stat_row(
                    self.t("Cache", "Буфер"),
                    format!("{:.1} s", snap.cache_duration),
                ))
                .child(self.stat_row("Ping", ping))
                .child(self.stat_row(
                    self.t("Drift", "Розсинхрон"),
                    format!("{:+} ms", self.last_drift_ms),
                )),
        )
    }

    fn render_tracks_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent();
        let mut audio_box = div().flex().flex_col().gap(px(4.0));
        let mut sub_box = div().flex().flex_col().gap(px(4.0));

        for tr in &self.mpv.snapshot.tracks {
            let tid = tr.id;
            let selected = tr.selected;
            let label = tr.display_label();
            match tr.kind {
                TrackKind::Audio => {
                    audio_box = audio_box.child(
                        div()
                            .id(SharedString::from(format!("aud-{tid}")))
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(c(if selected { accent.primary } else { BORDER }))
                            .bg(c(if selected { accent.soft } else { ELEVATED }))
                            .text_xs()
                            .text_color(c(if selected { accent.primary } else { TEXT_SECONDARY }))
                            .truncate()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.mpv.set_audio_track(Some(tid));
                                cx.notify();
                            }))
                            .child(label),
                    );
                }
                TrackKind::Sub => {
                    sub_box = sub_box.child(
                        div()
                            .id(SharedString::from(format!("sub-{tid}")))
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(c(if selected { accent.primary } else { BORDER }))
                            .bg(c(if selected { accent.soft } else { ELEVATED }))
                            .text_xs()
                            .text_color(c(if selected { accent.primary } else { TEXT_SECONDARY }))
                            .truncate()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.mpv.set_subtitle_track(Some(tid));
                                cx.notify();
                            }))
                            .child(label),
                    );
                }
                TrackKind::Video => {}
            }
        }

        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .child(self.t("Audio (local)", "Аудіо (локально)")),
            )
            .child(audio_box)
            .child(
                div()
                    .pt(px(6.0))
                    .border_t_1()
                    .border_color(c(BORDER))
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .child(self.t("Subtitles (local)", "Субтитри (локально)")),
            )
            .child(
                div()
                    .id("sub-off")
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(BORDER))
                    .bg(c(ELEVATED))
                    .text_xs()
                    .text_color(c(TEXT_SECONDARY))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(HOVER)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.mpv.set_subtitle_track(None);
                        cx.notify();
                    }))
                    .child(self.t("Off", "Вимкнено")),
            )
            .child(sub_box)
            .child(
                div()
                    .id("sub-load")
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(BORDER_ACTIVE))
                    .bg(c(ELEVATED))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(c(TEXT_PRIMARY))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(HOVER)))
                    .on_click(cx.listener(|this, _, _, _| {
                        this.spawn_subtitle_picker();
                    }))
                    .child(self.t("Load .srt / .vtt", "Завантажити .srt / .vtt")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("sub-delay-minus")
                            .flex_1()
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(c(BORDER))
                            .bg(c(ELEVATED))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.sub_offset -= 0.5;
                                this.mpv.set_sub_delay(this.config.sub_offset);
                                this.config.save();
                                cx.notify();
                            }))
                            .child("-0.5s"),
                    )
                    .child(
                        div()
                            .px(px(6.0))
                            .text_xs()
                            .text_color(c(TEXT_PRIMARY))
                            .child(format!("{:+.1}s", self.config.sub_offset)),
                    )
                    .child(
                        div()
                            .id("sub-delay-plus")
                            .flex_1()
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(c(BORDER))
                            .bg(c(ELEVATED))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.sub_offset += 0.5;
                                this.mpv.set_sub_delay(this.config.sub_offset);
                                this.config.save();
                                cx.notify();
                            }))
                            .child("+0.5s"),
                    ),
            )
            .child(
                div()
                    .pt(px(6.0))
                    .border_t_1()
                    .border_color(c(BORDER))
                    .id("pick-libmpv-btn")
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(BORDER))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .cursor_pointer()
                    .hover(|s| s.text_color(c(TEXT_PRIMARY)))
                    .on_click(cx.listener(|this, _, _, _| {
                        this.spawn_libmpv_picker();
                    }))
                    .child(self.t("Select libmpv-2.dll...", "Вибрати libmpv-2.dll...")),
            )
    }

    fn settings_section_title(&self, title: &'static str) -> impl IntoElement {
        div()
            .pt(px(6.0))
            .border_t_1()
            .border_color(c(BORDER))
            .text_xs()
            .text_color(c(TEXT_MUTED))
            .child(title)
    }

    fn render_settings_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent();
        let current_accent = self.config.accent;
        let current_lang = self.config.lang;
        let current_autohide = self.config.autohide_ms;
        let current_hwdec = self.config.hwdec_enabled;
        let current_cache_mb = self.config.cache_mb;
        let current_relaxed = self.config.relaxed_sync;
        let recent_count = self.config.recent_rooms.len();

        let accent_row = div()
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .children(AccentPreset::all().into_iter().map(|preset| {
                let pal = preset.palette();
                let active = current_accent == preset;
                let label = match preset {
                    AccentPreset::Amber => self.t("Amber", "Бурштин"),
                    AccentPreset::Cobalt => self.t("Cobalt", "Кобальт"),
                    AccentPreset::Emerald => self.t("Emerald", "Смарагд"),
                    AccentPreset::Slate => self.t("Slate", "Графіт"),
                };
                div()
                    .id(SharedString::from(format!("accent-{preset:?}")))
                    .w(px(128.0))
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if active { pal.primary } else { BORDER }))
                    .bg(c(if active { pal.soft } else { ELEVATED }))
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .text_xs()
                    .text_color(c(if active {
                        TEXT_PRIMARY
                    } else {
                        TEXT_SECONDARY
                    }))
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(pal.primary)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.config.accent = preset;
                        this.config.save();
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(10.0))
                            .h(px(10.0))
                            .rounded_full()
                            .flex_shrink_0()
                            .bg(c(pal.primary)),
                    )
                    .child(label)
            }));

        let lang_row = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .id("settings-lang-en")
                    .flex_1()
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if current_lang == crate::core::i18n::Lang::En {
                        accent.primary
                    } else {
                        BORDER
                    }))
                    .bg(c(if current_lang == crate::core::i18n::Lang::En {
                        accent.soft
                    } else {
                        ELEVATED
                    }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(c(if current_lang == crate::core::i18n::Lang::En {
                        accent.primary
                    } else {
                        TEXT_SECONDARY
                    }))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.config.lang = crate::core::i18n::Lang::En;
                        this.config.save();
                        cx.notify();
                    }))
                    .child("English (EN)"),
            )
            .child(
                div()
                    .id("settings-lang-uk")
                    .flex_1()
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if current_lang == crate::core::i18n::Lang::Uk {
                        accent.primary
                    } else {
                        BORDER
                    }))
                    .bg(c(if current_lang == crate::core::i18n::Lang::Uk {
                        accent.soft
                    } else {
                        ELEVATED
                    }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(c(if current_lang == crate::core::i18n::Lang::Uk {
                        accent.primary
                    } else {
                        TEXT_SECONDARY
                    }))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.config.lang = crate::core::i18n::Lang::Uk;
                        this.config.save();
                        cx.notify();
                    }))
                    .child("Українська (UA)"),
            );

        let autohide_row = div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .children(
                [
                    (2500u64, "2.5s"),
                    (5000u64, "5s"),
                    (0u64, self.t("Off", "Вимк.")),
                ]
                .into_iter()
                .map(|(ms, label)| {
                    let active = current_autohide == ms;
                    div()
                        .id(("settings-autohide", ms as usize))
                        .flex_1()
                        .py(px(5.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(c(if active { accent.primary } else { BORDER }))
                        .bg(c(if active { accent.soft } else { ELEVATED }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .text_color(c(if active {
                            accent.primary
                        } else {
                            TEXT_SECONDARY
                        }))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.config.autohide_ms = ms;
                            this.controls_hidden = false;
                            this.config.save();
                            cx.notify();
                        }))
                        .child(label)
                }),
            );

        let hwdec_row = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .id("settings-hwdec-auto")
                    .flex_1()
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if current_hwdec { accent.primary } else { BORDER }))
                    .bg(c(if current_hwdec { accent.soft } else { ELEVATED }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(c(if current_hwdec {
                        accent.primary
                    } else {
                        TEXT_SECONDARY
                    }))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.config.hwdec_enabled {
                            this.config.hwdec_enabled = true;
                            this.config.save();
                            if this.room_state.mode == RoomMode::Cinema && this.mpv.is_active() {
                                this.loaded_revision = 0;
                            }
                            cx.notify();
                        }
                    }))
                    .child(self.t("Auto (GPU)", "Авто (GPU)")),
            )
            .child(
                div()
                    .id("settings-hwdec-cpu")
                    .flex_1()
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if !current_hwdec { accent.primary } else { BORDER }))
                    .bg(c(if !current_hwdec { accent.soft } else { ELEVATED }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(c(if !current_hwdec {
                        accent.primary
                    } else {
                        TEXT_SECONDARY
                    }))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.config.hwdec_enabled {
                            this.config.hwdec_enabled = false;
                            this.config.save();
                            if this.room_state.mode == RoomMode::Cinema && this.mpv.is_active() {
                                this.loaded_revision = 0;
                            }
                            cx.notify();
                        }
                    }))
                    .child("CPU"),
            );

        let cache_row = div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .children([32u32, 64u32, 128u32].into_iter().map(|mb| {
                let active = current_cache_mb == mb;
                div()
                    .id(("settings-cache", mb as usize))
                    .flex_1()
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if active { accent.primary } else { BORDER }))
                    .bg(c(if active { accent.soft } else { ELEVATED }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(c(if active {
                        accent.primary
                    } else {
                        TEXT_SECONDARY
                    }))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.config.cache_mb = mb;
                        this.mpv.set_cache_mb(mb);
                        this.config.save();
                        cx.notify();
                    }))
                    .child(format!("{mb} MB"))
            }));

        let sync_row = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .id("settings-sync-normal")
                    .flex_1()
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if !current_relaxed { accent.primary } else { BORDER }))
                    .bg(c(if !current_relaxed { accent.soft } else { ELEVATED }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(c(if !current_relaxed {
                        accent.primary
                    } else {
                        TEXT_SECONDARY
                    }))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.config.relaxed_sync = false;
                        this.sync_engine.relaxed = false;
                        this.config.save();
                        cx.notify();
                    }))
                    .child(self.t("Normal (0.3s)", "Звич. (0.3s)")),
            )
            .child(
                div()
                    .id("settings-sync-relaxed")
                    .flex_1()
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(if current_relaxed { accent.primary } else { BORDER }))
                    .bg(c(if current_relaxed { accent.soft } else { ELEVATED }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(c(if current_relaxed {
                        accent.primary
                    } else {
                        TEXT_SECONDARY
                    }))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.config.relaxed_sync = true;
                        this.sync_engine.relaxed = true;
                        this.config.save();
                        cx.notify();
                    }))
                    .child(self.t("Relaxed (0.6s)", "М'який (0.6s)")),
            );

        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            // 1. Appearance
            .child(
                div()
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .child(self.t("Appearance", "Зовнішній вигляд")),
            )
            .child(accent_row)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .child(self.t("Language", "Мова")),
                    )
                    .child(lang_row),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .child(self.t("Auto-hide bars", "Автоприховування панелей")),
                    )
                    .child(autohide_row),
            )
            // 2. Network & Profile
            .child(self.settings_section_title(self.t("Network & Profile", "Мережа та профіль")))
            .child(self.render_input_box(
                "settings-input-name",
                self.t("Display Name", "Ваше ім'я"),
                &self.name_input,
                "Desktop",
                TextFieldTarget::Name,
                cx,
            ))
            .child(self.render_input_box(
                "settings-input-domain",
                self.t("Custom Domain", "Власний домен"),
                &self.custom_domain_input,
                "https://watch.example.xyz",
                TextFieldTarget::CustomDomain,
                cx,
            ))
            .child(
                div()
                    .id("settings-clear-recent")
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(BORDER))
                    .bg(c(ELEVATED))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_xs()
                    .text_color(c(TEXT_SECONDARY))
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(BORDER_ACTIVE)).text_color(c(TEXT_PRIMARY)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.config.recent_rooms.clear();
                        this.config.save();
                        this.show_toast(
                            this.t("Recent rooms cleared", "Історію кімнат очищено"),
                        );
                        cx.notify();
                    }))
                    .child(self.t("Clear Recent Rooms", "Очистити останні кімнати"))
                    .child(
                        div()
                            .text_color(c(TEXT_MUTED))
                            .child(format!("{recent_count}")),
                    ),
            )
            // 3. Playback & Sync
            .child(self.settings_section_title(
                self.t("Playback & Sync", "Відтворення та синхронізація"),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .child(self.t("HW Decode", "GPU декодування")),
                    )
                    .child(hwdec_row),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .child(self.t("Buffer Cache", "Буфер відео")),
                    )
                    .child(cache_row),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .child(self.t("Sync Profile", "Профіль синхронізації")),
                    )
                    .child(sync_row),
            )
            // 4. App
            .child(self.settings_section_title(self.t("App", "Програма")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_xs()
                    .child(
                        div()
                            .text_color(c(TEXT_SECONDARY))
                            .child(self.t("Version", "Версія")),
                    )
                    .child(
                        div()
                            .text_color(c(accent.primary))
                            .child(format!("v{}", crate::core::whats_new::CURRENT_VERSION)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("settings-check-updates")
                            .flex_1()
                            .py(px(6.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(c(BORDER_ACTIVE))
                            .bg(c(ELEVATED))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(c(TEXT_PRIMARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(HOVER)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                crate::core::updater::spawn_update_check(this.update_tx.clone());
                                this.show_toast(this.t(
                                    "Checking for updates...",
                                    "Перевірка оновлень...",
                                ));
                                cx.notify();
                            }))
                            .child(self.t("Check Updates", "Перевірити оновлення")),
                    )
                    .child(
                        div()
                            .id("settings-whats-new")
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(c(BORDER))
                            .bg(c(ELEVATED))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .cursor_pointer()
                            .hover(|s| s.border_color(c(BORDER_ACTIVE)).text_color(c(TEXT_PRIMARY)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_whats_new = true;
                                this.drawer = ActiveDrawer::None;
                                cx.notify();
                            }))
                            .child(self.t("What's New", "Що нового")),
                    ),
            )
    }

    fn render_stage(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent();
        if self.authenticated && self.room_state.mode == RoomMode::Screen {
            let is_host = self.is_host();
            let screen_active = self.host_screen_active;
            let screen_label = self.host_screen_label.clone();

            // When native screen capture is live with preview enabled (or viewer received frames), show it full-bleed inside GPUI!
            if (screen_active && self.host_screen_preview) || !is_host {
                if let Some(frame) = &self.mpv.latest_frame {
                    return div()
                        .relative()
                        .flex_1()
                        .h_full()
                        .bg(c(BG))
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            img(Arc::clone(frame))
                                .w_full()
                                .h_full()
                                .object_fit(ObjectFit::Contain),
                        )
                        .child(
                            div()
                                .absolute()
                                .top(px(12.0))
                                .right(px(12.0))
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(4.0))
                                .border_1()
                                .border_color(c(BORDER_ACTIVE))
                                .bg(c(SURFACE))
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(c(STATUS_OK)))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(screen_label.unwrap_or_else(|| "LIVE".into())),
                                )
                                .when(is_host, |el| {
                                    el.child(
                                        div()
                                            .id("hide-preview-overlay")
                                            .px(px(8.0))
                                            .py(px(3.0))
                                            .rounded(px(4.0))
                                            .border_1()
                                            .border_color(c(BORDER_ACTIVE))
                                            .bg(c(ELEVATED))
                                            .text_xs()
                                            .text_color(c(TEXT_PRIMARY))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.host_screen_preview = false;
                                                this.mpv.stop();
                                                cx.notify();
                                            }))
                                            .child(self.t("Hide Preview", "Сховати превʼю")),
                                    )
                                    .child(
                                        div()
                                            .id("stop-native-screen-overlay")
                                            .px(px(8.0))
                                            .py(px(3.0))
                                            .rounded(px(4.0))
                                            .bg(c(STATUS_ERR))
                                            .text_xs()
                                            .text_color(c(TEXT_PRIMARY))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, _| {
                                                if let Some(host) = &this.host {
                                                    host.send(HostCommand::StopScreen);
                                                }
                                            }))
                                            .child(self.t("Stop", "Стоп")),
                                    )
                                }),
                        );
                }
            }

            let browser_url = if is_host {
                if let Some(info) = &self.host_info {
                    format!(
                        "http://127.0.0.1:{}/?hostToken={}",
                        info.port, info.host_token
                    )
                } else {
                    self.invite_url.clone().unwrap_or_default()
                }
            } else {
                self.invite_url.clone().unwrap_or_default()
            };
            let current_source = self.screen_source.clone();
            let current_height = self.screen_height;
            let current_fps = self.screen_fps;
            let current_bitrate = self.screen_bitrate_mbps;
            let active_tab = self.screen_picker_tab;
            let sources_loading = self.screen_sources_loading;
            let filtered_sources: Vec<_> = self
                .screen_sources
                .iter()
                .filter(|item| {
                    if active_tab == 1 {
                        item.is_screen
                    } else {
                        !item.is_screen
                    }
                })
                .cloned()
                .collect();

            return div()
                .flex_1()
                .bg(c(BG))
                .flex()
                .items_center()
                .justify_center()
                .p(px(16.0))
                .child(
                    div()
                        .w(px(690.0))
                        .max_w_full()
                        .p(px(20.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(c(BORDER))
                        .bg(c(SURFACE))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .when(screen_active, |el| {
                                            el.child(
                                                div()
                                                    .w(px(8.0))
                                                    .h(px(8.0))
                                                    .rounded_full()
                                                    .bg(c(STATUS_OK)),
                                            )
                                        })
                                        .child(
                                            div().text_sm().text_color(c(TEXT_PRIMARY)).child(
                                                if screen_active {
                                                    self.t(
                                                        "Screen Share is LIVE — click any preview to switch",
                                                        "Трансляція йде — клікніть будь-яке превʼю для перемикання",
                                                    )
                                                } else {
                                                    self.t(
                                                        "Choose what to share",
                                                        "Виберіть, чим поділитися",
                                                    )
                                                },
                                            ),
                                        ),
                                )
                                .when(is_host, |el| {
                                    el.child(
                                        div()
                                            .id("refresh-windows")
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(4.0))
                                            .border_1()
                                            .border_color(c(BORDER_ACTIVE))
                                            .bg(c(ELEVATED))
                                            .text_xs()
                                            .text_color(c(TEXT_PRIMARY))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.screen_sources_loading = true;
                                                this.screen_windows =
                                                    crate::core::host::list_open_windows();
                                                crate::core::capture_preview::spawn_capture_sources_scan(
                                                    this.screen_sources_tx.clone(),
                                                );
                                                cx.notify();
                                            }))
                                            .child(if sources_loading {
                                                self.t("Scanning...", "Оновлення...")
                                            } else {
                                                self.t("Refresh", "Оновити")
                                            }),
                                    )
                                }),
                        )
                        .when_some(screen_label, |el, lbl| {
                            el.child(div().text_xs().text_color(c(STATUS_OK)).child(lbl))
                        })
                        .when_some(self.host_screen_error.clone(), |el, err_msg| {
                            el.child(
                                div()
                                    .p(px(8.0))
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(c(STATUS_ERR))
                                    .bg(c(0x2a14_14ff))
                                    .text_xs()
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(err_msg),
                            )
                        })
                        .when(is_host, |card| {
                            card.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.0))
                                    // Discord/Chromium-style tabs: Windows | Entire Screen
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .border_b_1()
                                            .border_color(c(BORDER))
                                            .child(
                                                div()
                                                    .id("tab-share-windows")
                                                    .flex_1()
                                                    .py(px(8.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .border_b_2()
                                                    .border_color(if active_tab == 0 {
                                                        c(accent.primary)
                                                    } else {
                                                        gpui::rgba(0x0000_0000)
                                                    })
                                                    .text_xs()
                                                    .text_color(c(if active_tab == 0 {
                                                        TEXT_PRIMARY
                                                    } else {
                                                        TEXT_SECONDARY
                                                    }))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.screen_picker_tab = 0;
                                                        if this.screen_sources.is_empty() {
                                                            this.screen_sources_loading = true;
                                                            crate::core::capture_preview::spawn_capture_sources_scan(
                                                                this.screen_sources_tx.clone(),
                                                            );
                                                        }
                                                        cx.notify();
                                                    }))
                                                    .child(self.t("Windows", "Вікно")),
                                            )
                                            .child(
                                                div()
                                                    .id("tab-share-screens")
                                                    .flex_1()
                                                    .py(px(8.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .border_b_2()
                                                    .border_color(if active_tab == 1 {
                                                        c(accent.primary)
                                                    } else {
                                                        gpui::rgba(0x0000_0000)
                                                    })
                                                    .text_xs()
                                                    .text_color(c(if active_tab == 1 {
                                                        TEXT_PRIMARY
                                                    } else {
                                                        TEXT_SECONDARY
                                                    }))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.screen_picker_tab = 1;
                                                        if this.screen_sources.is_empty() {
                                                            this.screen_sources_loading = true;
                                                            crate::core::capture_preview::spawn_capture_sources_scan(
                                                                this.screen_sources_tx.clone(),
                                                            );
                                                        }
                                                        cx.notify();
                                                    }))
                                                    .child(self.t("Entire Screen", "Весь екран")),
                                            ),
                                    )
                                    // Scrollable 3-column thumbnail grid
                                    .child(
                                        div()
                                            .id("screen-source-grid")
                                            .max_h(px(304.0))
                                            .overflow_y_scroll()
                                            .rounded(px(4.0))
                                            .border_1()
                                            .border_color(c(BORDER))
                                            .bg(c(BG))
                                            .p(px(10.0))
                                            .when(filtered_sources.is_empty(), |grid| {
                                                grid.flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .h(px(140.0))
                                                    .text_xs()
                                                    .text_color(c(TEXT_SECONDARY))
                                                    .child(if sources_loading {
                                                        self.t(
                                                            "Capturing window previews...",
                                                            "Завантаження превʼю вікон...",
                                                        )
                                                    } else {
                                                        self.t(
                                                            "No windows found — click Refresh",
                                                            "Вікна не знайдено — натисніть «Оновити»",
                                                        )
                                                    })
                                            })
                                            .when(!filtered_sources.is_empty(), |grid| {
                                                grid.flex()
                                                    .flex_wrap()
                                                    .gap(px(10.0))
                                                    .children(
                                                        filtered_sources
                                                            .into_iter()
                                                            .enumerate()
                                                            .map(|(idx, item)| {
                                                                let val = item.id.clone();
                                                                let selected =
                                                                    current_source == val;
                                                                let short = if item
                                                                    .title
                                                                    .chars()
                                                                    .count()
                                                                    > 26
                                                                {
                                                                    format!(
                                                                        "{}...",
                                                                        item.title
                                                                            .chars()
                                                                            .take(26)
                                                                            .collect::<String>()
                                                                    )
                                                                } else {
                                                                    item.title.clone()
                                                                };
                                                                div()
                                                                    .id(("src-card", idx))
                                                                    .w(px(200.0))
                                                                    .p(px(6.0))
                                                                    .rounded(px(6.0))
                                                                    .border_1()
                                                                    .border_color(c(if selected {
                                                                        accent.primary
                                                                    } else {
                                                                        BORDER
                                                                    }))
                                                                    .bg(c(if selected {
                                                                        ELEVATED
                                                                    } else {
                                                                        SURFACE
                                                                    }))
                                                                    .flex()
                                                                    .flex_col()
                                                                    .gap(px(6.0))
                                                                    .cursor_pointer()
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            this.screen_source =
                                                                                val.clone();
                                                                            if this
                                                                                .host_screen_active
                                                                                && !this
                                                                                    .host_screen_starting
                                                                            {
                                                                                if let Some(host) =
                                                                                    &this.host
                                                                                {
                                                                                    this.host_screen_starting = true;
                                                                                    this.host_screen_error = None;
                                                                                    host.send(HostCommand::StartScreen {
                                                                                        height: this.screen_height,
                                                                                        fps: this.screen_fps,
                                                                                        bitrate_mbps: this.screen_bitrate_mbps,
                                                                                        source: val.clone(),
                                                                                    });
                                                                                }
                                                                            }
                                                                            cx.notify();
                                                                        },
                                                                    ))
                                                                    .child(
                                                                        div()
                                                                            .w_full()
                                                                            .h(px(108.0))
                                                                            .rounded(px(4.0))
                                                                            .overflow_hidden()
                                                                            .bg(c(BG))
                                                                            .border_1()
                                                                            .border_color(c(BORDER))
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_center()
                                                                            .when_some(
                                                                                item.thumb,
                                                                                |box_el, frame| {
                                                                                    box_el.child(
                                                                                        img(frame)
                                                                                            .w_full()
                                                                                            .h_full()
                                                                                            .object_fit(ObjectFit::Cover),
                                                                                    )
                                                                                },
                                                                            ),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .text_xs()
                                                                            .text_color(c(
                                                                                if selected {
                                                                                    TEXT_PRIMARY
                                                                                } else {
                                                                                    TEXT_SECONDARY
                                                                                },
                                                                            ))
                                                                            .overflow_hidden()
                                                                            .whitespace_nowrap()
                                                                            .child(short),
                                                                    )
                                                            }),
                                                    )
                                            }),
                                    ),
                            )
                            // Resolution / FPS / Bitrate pills
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        div().flex().items_center().gap(px(4.0)).children(
                                            [720u32, 1080u32, 1440u32].into_iter().map(|h| {
                                                let active = current_height == h;
                                                div()
                                                    .id(("res-pill", h as usize))
                                                    .px(px(8.0))
                                                    .py(px(4.0))
                                                    .rounded(px(4.0))
                                                    .border_1()
                                                    .border_color(c(if active { accent.primary } else { BORDER }))
                                                    .bg(c(if active { ELEVATED } else { BG }))
                                                    .text_xs()
                                                    .text_color(c(if active { TEXT_PRIMARY } else { TEXT_SECONDARY }))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.screen_height = h;
                                                        if this.host_screen_active && !this.host_screen_starting {
                                                            if let Some(host) = &this.host {
                                                                this.host_screen_starting = true;
                                                                this.host_screen_error = None;
                                                                host.send(HostCommand::StartScreen {
                                                                    height: h,
                                                                    fps: this.screen_fps,
                                                                    bitrate_mbps: this.screen_bitrate_mbps,
                                                                    source: this.screen_source.clone(),
                                                                });
                                                            }
                                                        }
                                                        cx.notify();
                                                    }))
                                                    .child(format!("{h}p"))
                                            }),
                                        ),
                                    )
                                    .child(
                                        div().flex().items_center().gap(px(4.0)).children(
                                            [30u32, 60u32].into_iter().map(|f| {
                                                let active = current_fps == f;
                                                div()
                                                    .id(("fps-pill", f as usize))
                                                    .px(px(8.0))
                                                    .py(px(4.0))
                                                    .rounded(px(4.0))
                                                    .border_1()
                                                    .border_color(c(if active { accent.primary } else { BORDER }))
                                                    .bg(c(if active { ELEVATED } else { BG }))
                                                    .text_xs()
                                                    .text_color(c(if active { TEXT_PRIMARY } else { TEXT_SECONDARY }))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.screen_fps = f;
                                                        if this.host_screen_active && !this.host_screen_starting {
                                                            if let Some(host) = &this.host {
                                                                this.host_screen_starting = true;
                                                                this.host_screen_error = None;
                                                                host.send(HostCommand::StartScreen {
                                                                    height: this.screen_height,
                                                                    fps: f,
                                                                    bitrate_mbps: this.screen_bitrate_mbps,
                                                                    source: this.screen_source.clone(),
                                                                });
                                                            }
                                                        }
                                                        cx.notify();
                                                    }))
                                                    .child(format!("{f} fps"))
                                            }),
                                        ),
                                    ),
                            )
                            .child(
                                div().flex().items_center().justify_between().gap(px(8.0)).child(
                                    div().text_xs().text_color(c(TEXT_SECONDARY)).child(
                                        self.t("Max bitrate", "Макс. бітрейт"),
                                    ),
                                ).child(
                                    div().flex().items_center().gap(px(4.0)).children(
                                        [4u32, 6u32, 10u32, 12u32].into_iter().map(|b| {
                                            let active = current_bitrate == b;
                                            div()
                                                .id(("br-pill", b as usize))
                                                .px(px(8.0))
                                                .py(px(4.0))
                                                .rounded(px(4.0))
                                                .border_1()
                                                .border_color(c(if active { accent.primary } else { BORDER }))
                                                .bg(c(if active { ELEVATED } else { BG }))
                                                .text_xs()
                                                .text_color(c(if active { TEXT_PRIMARY } else { TEXT_SECONDARY }))
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.screen_bitrate_mbps = b;
                                                    if this.host_screen_active && !this.host_screen_starting {
                                                        if let Some(host) = &this.host {
                                                            this.host_screen_starting = true;
                                                            this.host_screen_error = None;
                                                            host.send(HostCommand::StartScreen {
                                                                height: this.screen_height,
                                                                fps: this.screen_fps,
                                                                bitrate_mbps: b,
                                                                source: this.screen_source.clone(),
                                                            });
                                                        }
                                                    }
                                                    cx.notify();
                                                }))
                                                .child(format!("{b}M"))
                                        }),
                                    ),
                                ),
                            )
                        })
                        .when(!is_host, |card| {
                            card.child(div().text_xs().text_color(c(TEXT_SECONDARY)).child(self.t(
                                "Open the live stream in your browser or wait for host capture.",
                                "Відкрийте трансляцію в браузері або зачекайте на старт від хоста.",
                            )))
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .when(is_host, |row| {
                                    let src = current_source.clone();
                                    let starting = self.host_screen_starting;
                                    let dots = self.anim_dots();
                                    let btn_label = if screen_active {
                                        self.t("Stop Capture", "Зупинити").to_string()
                                    } else if starting {
                                        format!(
                                            "{}{dots}",
                                            self.t("Starting capture", "Запуск трансляції")
                                        )
                                    } else {
                                        self.t("Start Screen Capture", "Захопити екран").to_string()
                                    };
                                    row.child(
                                        div()
                                            .id("toggle-native-screen")
                                            .px(px(14.0))
                                            .py(px(6.0))
                                            .rounded(px(4.0))
                                            .bg(c(if screen_active {
                                                STATUS_ERR
                                            } else if starting {
                                                ELEVATED
                                            } else {
                                                accent.primary
                                            }))
                                            .border_1()
                                            .border_color(c(if screen_active {
                                                STATUS_ERR
                                            } else {
                                                accent.primary
                                            }))
                                            .text_xs()
                                            .text_color(c(if screen_active || starting {
                                                TEXT_PRIMARY
                                            } else {
                                                BG
                                            }))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if this.host_screen_starting {
                                                    return;
                                                }
                                                if let Some(host) = &this.host {
                                                    if screen_active {
                                                        host.send(HostCommand::StopScreen);
                                                    } else {
                                                        this.host_screen_starting = true;
                                                        this.host_screen_error = None;
                                                        host.send(HostCommand::StartScreen {
                                                            height: current_height,
                                                            fps: current_fps,
                                                            bitrate_mbps: current_bitrate,
                                                            source: src.clone(),
                                                        });
                                                        cx.notify();
                                                    }
                                                }
                                            }))
                                            .child(btn_label),
                                    )
                                })
                                .when(is_host && screen_active && !self.host_screen_preview, |row| {
                                    row.child(
                                        div()
                                            .id("show-host-preview")
                                            .px(px(12.0))
                                            .py(px(6.0))
                                            .rounded(px(4.0))
                                            .border_1()
                                            .border_color(c(BORDER_ACTIVE))
                                            .bg(c(ELEVATED))
                                            .text_xs()
                                            .text_color(c(TEXT_PRIMARY))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.host_screen_preview = true;
                                                if let Some(info) = &this.host_info {
                                                    let url = format!(
                                                        "http://127.0.0.1:{}/api/screen/stream.ts",
                                                        info.port
                                                    );
                                                    let _ = this.mpv.open(&url, 0.0, false, 0.0, true);
                                                }
                                                cx.notify();
                                            }))
                                            .child(self.t("Show Preview", "Показати превʼю")),
                                    )
                                })
                                .when(!is_host, |row| {
                                    row.child(
                                        div()
                                            .id("retry-native-screen")
                                            .px(px(14.0))
                                            .py(px(6.0))
                                            .rounded(px(4.0))
                                            .bg(c(accent.primary))
                                            .text_xs()
                                            .text_color(c(BG))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.viewer_screen_loaded = false;
                                                if let Some(base_url) = this.base_url.clone() {
                                                    let stream_url =
                                                        format!("{base_url}/api/screen/stream.ts");
                                                    let _ = this.mpv.open(
                                                        &stream_url,
                                                        0.0,
                                                        false,
                                                        this.effective_volume(),
                                                        true,
                                                    );
                                                    this.viewer_screen_loaded = true;
                                                }
                                                cx.notify();
                                            }))
                                            .child(self.t("Watch / Retry", "Дивитись / Оновити")),
                                    )
                                })
                                .child(
                                    div()
                                        .id("open-browser")
                                        .px(px(14.0))
                                        .py(px(6.0))
                                        .rounded(px(4.0))
                                        .border_1()
                                        .border_color(c(BORDER_ACTIVE))
                                        .bg(c(ELEVATED))
                                        .text_xs()
                                        .text_color(c(TEXT_PRIMARY))
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |_, _, _, _| {
                                            if !browser_url.is_empty() {
                                                let _ = open::that(&browser_url);
                                            }
                                        }))
                                        .child(self.t("Open in Browser (WebRTC)", "Браузер (WebRTC)")),
                                ),
                        ),
                );
        }

        // Pure in-process libmpv BGRA texture rendered directly inside GPUI's DirectX 11 pipeline!
        if let Some(frame) = &self.mpv.latest_frame {
            return div()
                .flex_1()
                .h_full()
                .bg(c(BG))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    img(Arc::clone(frame))
                        .w_full()
                        .h_full()
                        .object_fit(ObjectFit::Contain),
                );
        }

        div()
            .flex_1()
            .bg(c(BG))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(12.0))
                    .child(div().text_sm().text_color(c(TEXT_PRIMARY)).child(self.t(
                        "Drop or open a movie to start watching",
                        "Відкрий фільм, щоб почати перегляд",
                    )))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("empty-open")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(4.0))
                                    .bg(c(accent.primary))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .text_xs()
                                    .text_color(c(BG))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(c(accent.hover)))
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.spawn_movie_picker();
                                    }))
                                    .child(icon("icons/folder-open.svg", 13.0, BG))
                                    .child(self.t("Open Movie...", "Відкрити фільм...")),
                            )
                            .child(
                                div()
                                    .id("empty-join")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(c(BORDER_ACTIVE))
                                    .bg(c(SURFACE))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .text_xs()
                                    .text_color(c(TEXT_PRIMARY))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(c(HOVER)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.drawer = ActiveDrawer::Join;
                                        cx.notify();
                                    }))
                                    .child(icon("icons/log-in.svg", 13.0, TEXT_PRIMARY))
                                    .child(self.t("Join Room", "Увійти в кімнату")),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_MUTED))
                            .child(self.status_text.clone()),
                    ),
            )
    }
}

impl Render for CineCastApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent();
        if !self.initial_focus_done {
            self.initial_focus_done = true;
            window.focus(&self.focus_handle, cx);
        }

        // Release superseded video frame textures from GPUI's atlas immediately.
        for old in self.pending_drop_images.drain(..) {
            let _ = window.drop_image(old);
        }
        self.pending_drop_images.shrink_to(4);

        // Keep libmpv render buffer matched to the video viewport size (aspect-friendly).
        let vp = window.viewport_size();
        let right_inset = if self.drawer != ActiveDrawer::None {
            DRAWER_WIDTH
        } else {
            0.0
        };
        let target_w = (f32::from(vp.width) - right_inset).max(320.0) as u32;
        let target_h = (f32::from(vp.height) - TOPBAR_HEIGHT - TRANSPORT_HEIGHT).max(180.0) as u32;
        self.mpv.set_render_size(target_w, target_h);

        let mut middle = div().flex_1().min_h_0().w_full().flex().overflow_hidden();
        middle = middle.child(self.render_stage(cx));
        if self.drawer != ActiveDrawer::None {
            middle = middle.child(self.render_drawer(cx));
        }

        let mut root = div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .relative()
            .w_full()
            .h_full()
            .bg(c(BG))
            .flex()
            .flex_col()
            .overflow_hidden();
        if !self.controls_hidden {
            root = root.child(self.render_topbar(cx));
        }
        root = root.child(middle);
        if !self.controls_hidden {
            root = root.child(self.render_transport(cx));
        }

        if self.show_whats_new {
            let wn = crate::core::whats_new::current_whats_new(self.config.lang);
            let release_url = wn.release_url;
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(gpui::rgba(0x0000_0099))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .w(px(500.0))
                            .max_w(px(500.0))
                            .overflow_hidden()
                            .p(px(20.0))
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(c(accent.primary))
                            .bg(c(SURFACE))
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(c(TEXT_PRIMARY))
                                            .child(wn.title),
                                    )
                                    .child(
                                        div()
                                            .px(px(8.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .bg(c(accent.soft))
                                            .border_1()
                                            .border_color(c(accent.primary))
                                            .text_xs()
                                            .text_color(c(accent.primary))
                                            .child(format!("v{}", wn.version)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .children(wn.items.iter().map(|item| {
                                        div()
                                            .flex()
                                            .items_start()
                                            .gap(px(8.0))
                                            .text_xs()
                                            .text_color(c(TEXT_SECONDARY))
                                            .child(
                                                div()
                                                    .mt(px(5.0))
                                                    .w(px(5.0))
                                                    .h(px(5.0))
                                                    .rounded_full()
                                                    .flex_shrink_0()
                                                    .bg(c(accent.primary)),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .child(*item),
                                            )
                                    })),
                            )
                            .child(
                                div()
                                    .pt(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .id("whats-new-github")
                                            .px(px(12.0))
                                            .py(px(6.0))
                                            .rounded(px(4.0))
                                            .border_1()
                                            .border_color(c(BORDER_ACTIVE))
                                            .bg(c(ELEVATED))
                                            .text_xs()
                                            .text_color(c(TEXT_PRIMARY))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |_, _, _, _| {
                                                let _ = open::that(release_url);
                                            }))
                                            .child(self.t("Release notes", "На GitHub")),
                                    )
                                    .child(
                                        div()
                                            .id("whats-new-close")
                                            .px(px(14.0))
                                            .py(px(6.0))
                                            .rounded(px(4.0))
                                            .bg(c(accent.primary))
                                            .text_xs()
                                            .text_color(c(BG))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.show_whats_new = false;
                                                this.config.last_seen_version =
                                                    crate::core::whats_new::CURRENT_VERSION
                                                        .to_string();
                                                this.config.save();
                                                cx.notify();
                                            }))
                                            .child(self.t("Got it", "Зрозуміло")),
                                    ),
                            ),
                    ),
            );
        }

        if let Some((msg, expires)) = &self.osd {
            if Instant::now() < *expires {
                root = root.child(
                    div()
                        .absolute()
                        .top(px(TOPBAR_HEIGHT + 12.0))
                        .left(px(16.0))
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(c(accent.primary))
                        .bg(c(SURFACE))
                        .text_xs()
                        .text_color(c(TEXT_PRIMARY))
                        .child(msg.clone()),
                );
            }
        }

        if let Some((msg, accent, expires)) = &self.toast {
            if Instant::now() < *expires {
                let col = *accent;
                root = root.child(
                    div()
                        .absolute()
                        .bottom(px(TRANSPORT_HEIGHT + 14.0))
                        .right(px(16.0))
                        .max_w(px(420.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(c(col))
                        .bg(c(ELEVATED))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .text_xs()
                        .text_color(c(TEXT_PRIMARY))
                        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(c(col)))
                        .child(msg.clone()),
                );
            }
        }

        root
    }
}

impl Drop for CineCastApp {
    fn drop(&mut self) {
        self.mpv.shutdown();
        if let Some(host) = self.host.take() {
            host.shutdown();
        }
    }
}

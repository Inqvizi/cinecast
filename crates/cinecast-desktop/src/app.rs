use std::{
    sync::mpsc as std_mpsc,
    time::{Duration, Instant},
};

use cinecast_server::tunnel::TunnelStatus;
use gpui::{
    div, prelude::*, px, ClipboardItem, Context, FocusHandle, IntoElement, KeyDownEvent,
    SharedString, Window, WindowControlArea,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::{
    core::{
        host::{HostCommand, HostController, HostEvent, HostInfo},
        i18n::I18n,
        mpv_ipc::{resolve_mpv_binary, MpvIpc, TrackKind},
        protocol::{
            format_timecode, now_ms, parse_room_url, parse_timestamp_input, AuthRole, Participant,
            PlaybackAction, RoomMode, RoomState, SyncStatus,
        },
        storage::DesktopConfig,
        sync::{DriftDecision, SyncEngine},
        ws_client::{WsCommand, WsEvent, WsWorker},
    },
    ui::theme::{
        c, ACCENT, ACCENT_HOVER, ACCENT_SOFT, BG, BORDER, BORDER_ACTIVE, ELEVATED, HOVER,
        STATUS_ERR, STATUS_OK, STATUS_WARN, SURFACE, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
    },
};

const TITLEBAR_HEIGHT: f32 = 38.0;
const SIDEBAR_WIDTH: f32 = 264.0;
const TRANSPORT_HEIGHT: f32 = 62.0;
const STATUS_BAR_HEIGHT: f32 = 24.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Host,
    Rooms,
    People,
    Tracks,
    Stats,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFieldTarget {
    Url,
    Pin,
    Name,
    JumpTime,
}

pub struct CineCastApp {
    i18n: I18n,
    config: DesktopConfig,
    focus_handle: FocusHandle,

    sidebar_tab: SidebarTab,
    active_input: Option<TextFieldTarget>,
    jump_modal_open: bool,

    url_input: String,
    pin_input: String,
    name_input: String,
    jump_input: String,

    connected: bool,
    authenticated: bool,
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
    host_media_summary: Option<String>,
    pending_host_media: Option<std::path::PathBuf>,
    mpv: MpvIpc,
    mpv_path: Option<String>,
    loaded_revision: u64,
    last_sync_tick: Instant,
    last_telemetry_tick: Instant,
    is_fullscreen: bool,
}

impl CineCastApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let config = DesktopConfig::load();
        let i18n = I18n::load();
        let mpv_path = resolve_mpv_binary(config.mpv_override_path.as_deref());
        let status_text = match &mpv_path {
            Some(p) => format!("mpv ready: {p}"),
            None => i18n
                .ui(
                    config.lang,
                    "mpv.exe not found — install shinchiro.mpv or pick path in Settings",
                    "mpv.exe не знайдено — встановіть shinchiro.mpv або вкажіть шлях у Налаштуваннях",
                )
                .to_string(),
        };
        let default_url = config
            .recent_rooms
            .first()
            .map(|r| r.url.clone())
            .unwrap_or_else(|| "http://127.0.0.1:38420".to_string());
        let name_input = config.display_name.clone();

        // Background ticker drains WebSocket + mpv IPC events smoothly without blocking UI.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let ok = this.update(cx, |app, cx| {
                app.tick_workers(None);
                cx.notify();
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
            sidebar_tab: SidebarTab::Host,
            active_input: None,
            jump_modal_open: false,
            url_input: default_url,
            pin_input: String::new(),
            name_input,
            jump_input: String::new(),
            connected: false,
            authenticated: false,
            peer_id: None,
            role: AuthRole::Viewer,
            base_url: None,
            invite_url: None,
            stream_token: None,
            status_text,
            room_state: RoomState::default(),
            participants: Vec::new(),
            sync_engine: SyncEngine::new(),
            last_drift_ms: 0,
            last_sync_status: SyncStatus::Synced,
            ws: None,
            ws_rx: None,
            host: None,
            host_rx: None,
            host_info: None,
            host_tunnel: TunnelStatus::Stopped,
            host_media_summary: None,
            pending_host_media: None,
            mpv: MpvIpc::new(),
            mpv_path,
            loaded_revision: 0,
            last_sync_tick: Instant::now(),
            last_telemetry_tick: Instant::now(),
            is_fullscreen: false,
        }
    }

    fn t(&self, en: &'static str, uk: &'static str) -> &'static str {
        self.i18n.ui(self.config.lang, en, uk)
    }

    fn connect(&mut self) {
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

        self.disconnect();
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
        self.ws = Some(worker);
        self.ws_rx = Some(rx);
        self.status_text = self.t("Connecting...", "Підключення...").to_string();
    }

    fn disconnect(&mut self) {
        self.mpv.stop();
        self.ws = None;
        self.ws_rx = None;
        self.connected = false;
        self.authenticated = false;
        self.peer_id = None;
        self.role = AuthRole::Viewer;
        self.stream_token = None;
        self.participants.clear();
        self.loaded_revision = 0;
        self.sync_engine.reset();
        self.last_drift_ms = 0;
        self.last_sync_status = SyncStatus::Synced;
        self.status_text = self.t("Disconnected", "Відключено").to_string();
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

    fn pick_mpv_binary(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("mpv executable", &["exe"])
            .pick_file()
        {
            let path_str = path.to_string_lossy().into_owned();
            self.config.mpv_override_path = Some(path_str.clone());
            self.config.save();
            self.mpv_path = Some(path_str.clone());
            self.status_text = format!("mpv: {path_str}");
        }
    }

    fn load_external_subtitle(&self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Subtitles", &["srt", "vtt", "ass", "ssa"])
            .pick_file()
        {
            self.mpv.add_external_subtitle(&path.to_string_lossy());
        }
    }

    fn start_hosting(&mut self, open_picker_after: bool) {
        if self.host.is_none() {
            let (controller, rx) = HostController::start();
            self.host = Some(controller);
            self.host_rx = Some(rx);
            self.status_text = self
                .t("Starting host server...", "Запуск сервера хоста...")
                .to_string();
        }
        if open_picker_after {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Video", &["mkv", "mp4", "mov", "webm"])
                .pick_file()
            {
                if let Some(host) = &self.host {
                    if self.host_info.is_some() {
                        host.send(HostCommand::LoadMedia { path });
                    } else {
                        self.pending_host_media = Some(path);
                    }
                }
            }
        }
    }

    fn stop_hosting(&mut self) {
        self.disconnect();
        if let Some(host) = self.host.take() {
            host.shutdown();
        }
        self.host_rx = None;
        self.host_info = None;
        self.host_media_summary = None;
        self.pending_host_media = None;
        self.host_tunnel = TunnelStatus::Stopped;
        self.status_text = self
            .t("Host server stopped", "Сервер хоста зупинено")
            .to_string();
    }

    fn open_host_movie_picker(&mut self) {
        if self.host.is_none() {
            self.start_hosting(true);
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Video", &["mkv", "mp4", "mov", "webm"])
            .pick_file()
        {
            if let Some(host) = &self.host {
                host.send(HostCommand::LoadMedia { path });
            }
        }
    }

    fn tick_workers(&mut self, parent_hwnd: Option<isize>) {
        // Process embedded host server events first.
        let mut host_events = Vec::new();
        if let Some(rx) = &self.host_rx {
            while let Ok(ev) = rx.try_recv() {
                host_events.push(ev);
            }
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

                    // Auto-connect this GPUI window to its own local server as HOST.
                    let (worker, rx) = WsWorker::spawn(ws_url, Some(key), None, Some(token), name);
                    self.base_url = Some(base_url);
                    self.invite_url = Some(invite);
                    self.ws = Some(worker);
                    self.ws_rx = Some(rx);
                    self.status_text = self
                        .t("Hosting room locally", "Хостинг кімнати запущено")
                        .to_string();

                    if let Some(pending) = self.pending_host_media.take() {
                        if let Some(host) = &self.host {
                            host.send(HostCommand::LoadMedia { path: pending });
                        }
                    }
                }
                HostEvent::MediaLoaded {
                    file_name,
                    duration,
                    video_codec,
                    audio_tracks,
                    sub_tracks,
                } => {
                    self.host_media_summary = Some(format!(
                        "{video_codec} · {} · A:{audio_tracks} S:{sub_tracks}",
                        format_timecode(duration)
                    ));
                    self.status_text = format!("Loaded: {file_name}");
                }
                HostEvent::Tunnel(status) => {
                    self.host_tunnel = status;
                }
                HostEvent::Error(msg) => {
                    self.status_text = msg;
                }
                HostEvent::Stopped => {
                    self.host_info = None;
                }
            }
        }

        let mut events = Vec::new();
        if let Some(rx) = &self.ws_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        for ev in events {
            match ev {
                WsEvent::Connected => {
                    self.connected = true;
                    self.status_text = self.t("Authenticating...", "Авторизація...").to_string();
                }
                WsEvent::Disconnected(reason) => {
                    self.connected = false;
                    self.authenticated = false;
                    self.mpv.stop();
                    self.loaded_revision = 0;
                    self.status_text = format!("Disconnected: {reason}");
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
                    self.status_text = self
                        .t(
                            "Joined room (Direct HTTP Range -> mpv)",
                            "У кімнаті (Прямий HTTP Range -> mpv)",
                        )
                        .to_string();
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
                    self.status_text = msg;
                }
            }
        }

        self.mpv.poll_events();

        // Hide embedded mpv cleanly whenever screen share mode or jump modal is active.
        let should_show_mpv = self.authenticated
            && self.room_state.mode == RoomMode::Cinema
            && self.room_state.media_revision > 0
            && !self.jump_modal_open;

        if self.mpv.is_running() {
            self.mpv.set_visible(should_show_mpv);
        }

        if self.authenticated
            && self.room_state.mode == RoomMode::Cinema
            && self.room_state.media_revision > 0
            && self.room_state.media_revision != self.loaded_revision
        {
            if let (Some(mpv_path), Some(base_url), Some(token), Some(hwnd)) = (
                &self.mpv_path,
                &self.base_url,
                &self.stream_token,
                parent_hwnd,
            ) {
                let stream_url = format!("{base_url}/api/media/stream?key={token}");
                let start = self.current_target_time();
                match self.mpv.open_embedded(
                    mpv_path,
                    hwnd,
                    &stream_url,
                    start,
                    !self.room_state.is_playing,
                    self.effective_volume(),
                    self.config.hwdec_enabled,
                ) {
                    Ok(()) => {
                        self.loaded_revision = self.room_state.media_revision;
                        self.mpv.set_sub_scale(self.config.sub_scale);
                        self.mpv.set_sub_delay(self.config.sub_offset);
                        self.sync_engine
                            .suppress_remote_echo(Duration::from_secs(2));
                    }
                    Err(err) => {
                        self.status_text = err;
                    }
                }
            }
        }

        // Apply authoritative sync policy every 450ms while mpv is active.
        if self.mpv.is_running() && self.last_sync_tick.elapsed() >= Duration::from_millis(450) {
            self.last_sync_tick = Instant::now();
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
                    DriftDecision::Synced { speed, .. } | DriftDecision::SoftSync { speed, .. } => {
                        self.mpv.set_speed(speed);
                    }
                    DriftDecision::HardSeek { target_time, .. } => {
                        self.mpv.set_speed(1.0);
                        self.mpv.seek_absolute(target_time);
                        self.sync_engine
                            .suppress_remote_echo(Duration::from_millis(900));
                    }
                }
            }
        }

        // Report client telemetry every 3 seconds so host/friends see accurate ping & drift.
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
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;
        let shift = event.keystroke.modifiers.shift;

        // Text input routing when a sidebar/modal field is focused.
        if let Some(target) = self.active_input {
            if key == "escape" {
                self.active_input = None;
                self.jump_modal_open = false;
                cx.notify();
                return;
            }
            if key == "enter" {
                match target {
                    TextFieldTarget::Url | TextFieldTarget::Pin | TextFieldTarget::Name => {
                        self.active_input = None;
                        self.connect();
                    }
                    TextFieldTarget::JumpTime => {
                        if let Some(sec) = parse_timestamp_input(&self.jump_input) {
                            self.send_control(PlaybackAction::Seek, sec);
                        }
                        self.jump_input.clear();
                        self.active_input = None;
                        self.jump_modal_open = false;
                    }
                }
                cx.notify();
                return;
            }
            if key == "backspace" {
                self.field_mut(target).pop();
                cx.notify();
                return;
            }
            if ctrl && key == "v" {
                if let Some(item) = cx.read_from_clipboard() {
                    if let Some(text) = item.text() {
                        self.field_mut(target).push_str(text.trim());
                        cx.notify();
                    }
                }
                return;
            }
            if !ctrl && !event.keystroke.modifiers.alt {
                if let Some(ch) = &event.keystroke.key_char {
                    self.field_mut(target).push_str(ch);
                    cx.notify();
                    return;
                }
            }
            return;
        }

        if ctrl && key == "b" {
            self.config.sidebar_open = !self.config.sidebar_open;
            self.config.save();
            cx.notify();
            return;
        }
        if ctrl && key == "g" {
            self.jump_modal_open = !self.jump_modal_open;
            self.active_input = if self.jump_modal_open {
                Some(TextFieldTarget::JumpTime)
            } else {
                None
            };
            cx.notify();
            return;
        }

        match key {
            "space" | "k" => {
                if self.authenticated && self.room_state.mode == RoomMode::Cinema {
                    let action = if self.room_state.is_playing {
                        PlaybackAction::Pause
                    } else {
                        PlaybackAction::Play
                    };
                    self.send_control(action, self.current_target_time());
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
            }
            "j" => self.send_control(
                PlaybackAction::Seek,
                (self.current_target_time() - 10.0).max(0.0),
            ),
            "l" => self.send_control(PlaybackAction::Seek, self.current_target_time() + 10.0),
            "up" => {
                self.config.volume = (self.config.volume + 5.0).clamp(0.0, 100.0);
                self.config.save();
                self.mpv.set_volume(self.effective_volume());
            }
            "down" => {
                self.config.volume = (self.config.volume - 5.0).clamp(0.0, 100.0);
                self.config.save();
                self.mpv.set_volume(self.effective_volume());
            }
            "m" => {
                self.config.muted = !self.config.muted;
                self.config.save();
                self.mpv.set_volume(self.effective_volume());
            }
            "f" => {
                self.is_fullscreen = !self.is_fullscreen;
                window.toggle_fullscreen();
            }
            "h" => {
                self.config.sidebar_open = true;
                self.sidebar_tab = SidebarTab::Stats;
            }
            _ => {}
        }
        cx.notify();
    }

    fn field_mut(&mut self, target: TextFieldTarget) -> &mut String {
        match target {
            TextFieldTarget::Url => &mut self.url_input,
            TextFieldTarget::Pin => &mut self.pin_input,
            TextFieldTarget::Name => &mut self.name_input,
            TextFieldTarget::JumpTime => &mut self.jump_input,
        }
    }

    fn render_titlebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dot_color = if self.authenticated {
            STATUS_OK
        } else if self.connected {
            STATUS_WARN
        } else {
            TEXT_MUTED
        };
        let role_label = match self.role {
            AuthRole::Host => self.t("HOST", "ХОСТ"),
            AuthRole::Viewer => self.t("VIEWER", "ГЛЯДАЧ"),
        };
        let title = self.room_state.media_title.clone().unwrap_or_else(|| {
            self.t("No media loaded", "Медіа не завантажено")
                .to_string()
        });

        div()
            .h(px(TITLEBAR_HEIGHT))
            .w_full()
            .bg(c(SURFACE))
            .border_b_1()
            .border_color(c(BORDER))
            .flex()
            .items_center()
            .justify_between()
            .px(px(10.0))
            .child(
                // Left cluster: Sidebar toggle, Brand, Role badge, Media title
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("toggle-sidebar")
                            .px(px(7.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(c(if self.config.sidebar_open {
                                BORDER_ACTIVE
                            } else {
                                BORDER
                            }))
                            .bg(c(if self.config.sidebar_open {
                                ELEVATED
                            } else {
                                SURFACE
                            }))
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(HOVER)).text_color(c(TEXT_PRIMARY)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.sidebar_open = !this.config.sidebar_open;
                                this.config.save();
                                cx.notify();
                            }))
                            .child("▤"),
                    )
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
                            .bg(c(ELEVATED))
                            .text_xs()
                            .text_color(c(ACCENT))
                            .child(role_label),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .max_w(px(380.0))
                            .truncate()
                            .child(title),
                    ),
            )
            // Draggable spacer matching Arke's custom frameless titlebar
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            // Right cluster: EN/UA toggle + native window controls
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("lang-toggle")
                            .px(px(7.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(c(BORDER))
                            .bg(c(ELEVATED))
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(HOVER)).text_color(c(TEXT_PRIMARY)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.config.lang = this.config.lang.toggle();
                                this.config.save();
                                cx.notify();
                            }))
                            .child(self.config.lang.code()),
                    )
                    .child(
                        div()
                            .id("win-min")
                            .w(px(28.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(HOVER)).text_color(c(TEXT_PRIMARY)))
                            .window_control_area(WindowControlArea::Min)
                            .child("—"),
                    )
                    .child(
                        div()
                            .id("win-max")
                            .w(px(28.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(HOVER)).text_color(c(TEXT_PRIMARY)))
                            .window_control_area(WindowControlArea::Max)
                            .child("□"),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .w(px(28.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(STATUS_ERR)).text_color(c(TEXT_PRIMARY)))
                            .window_control_area(WindowControlArea::Close)
                            .child("×"),
                    ),
            )
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = [
            (SidebarTab::Host, self.t("Host", "Хост")),
            (SidebarTab::Rooms, self.t("Join", "Вхід")),
            (SidebarTab::People, self.t("People", "Люди")),
            (SidebarTab::Tracks, self.t("Tracks", "Дор.")),
            (SidebarTab::Stats, self.t("Stats", "Статс")),
            (SidebarTab::Settings, self.t("Prefs", "Опц.")),
        ];

        let mut tab_row = div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(6.0))
            .border_b_1()
            .border_color(c(BORDER));

        for (tab, label) in tabs {
            let active = self.sidebar_tab == tab;
            tab_row = tab_row.child(
                div()
                    .id(SharedString::from(format!("tab-{label}")))
                    .flex_1()
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .cursor_pointer()
                    .bg(c(if active { ACCENT_SOFT } else { SURFACE }))
                    .text_color(c(if active { ACCENT } else { TEXT_SECONDARY }))
                    .hover(|s| s.bg(c(HOVER)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sidebar_tab = tab;
                        cx.notify();
                    }))
                    .child(label),
            );
        }

        let body = match self.sidebar_tab {
            SidebarTab::Host => self.render_host_tab(cx).into_any_element(),
            SidebarTab::Rooms => self.render_rooms_tab(cx).into_any_element(),
            SidebarTab::People => self.render_people_tab().into_any_element(),
            SidebarTab::Tracks => self.render_tracks_tab(cx).into_any_element(),
            SidebarTab::Stats => self.render_stats_tab().into_any_element(),
            SidebarTab::Settings => self.render_settings_tab(cx).into_any_element(),
        };

        div()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .bg(c(SURFACE))
            .border_r_1()
            .border_color(c(BORDER))
            .flex()
            .flex_col()
            .child(tab_row)
            .child(
                div()
                    .flex_1()
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(body),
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
        let focused = self.active_input == Some(target);
        let display = if value.is_empty() {
            placeholder.to_string()
        } else if focused {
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
                    .border_color(c(if focused { ACCENT } else { BORDER }))
                    .bg(c(BG))
                    .text_xs()
                    .text_color(c(if value.is_empty() {
                        TEXT_MUTED
                    } else {
                        TEXT_PRIMARY
                    }))
                    .truncate()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.active_input = Some(target);
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }))
                    .child(display),
            )
    }

    fn render_host_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(info) = self.host_info.clone() else {
            return div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_SECONDARY))
                        .child(self.t(
                            "Host a movie directly from this window. Desktop friends stream raw HTTP Range; browser friends get lazy HLS.",
                            "Хостіть фільм прямо з цього вікна. Десктоп-друзі дивляться без транскоду, браузер — через лінивий HLS.",
                        )),
                )
                .child(
                    div()
                        .id("host-open-start")
                        .py(px(8.0))
                        .rounded(px(4.0))
                        .bg(c(ACCENT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .text_color(c(BG))
                        .cursor_pointer()
                        .hover(|s| s.bg(c(ACCENT_HOVER)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.start_hosting(true);
                            cx.notify();
                        }))
                        .child(self.t("Open Movie & Host...", "Відкрити фільм і хостити...")),
                )
                .child(
                    div()
                        .id("host-start-only")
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
                            this.start_hosting(false);
                            cx.notify();
                        }))
                        .child(self.t("Start Room Server", "Запустити сервер кімнати")),
                );
        };

        let lan_url = info.primary_lan_url();
        let lan_url_copy = lan_url.clone();
        let tunnel_active = matches!(self.host_tunnel, TunnelStatus::Active { .. });
        let tunnel_url = match &self.host_tunnel {
            TunnelStatus::Active { url } => Some(format!(
                "{}/?key={}",
                url.trim_end_matches('/'),
                info.room_key
            )),
            _ => None,
        };
        let tunnel_copy = tunnel_url.clone();
        let tunnel_btn_label = match &self.host_tunnel {
            TunnelStatus::Active { .. } => self.t("Stop Tunnel", "Зупинити тунель"),
            TunnelStatus::Starting => self.t("Starting...", "Запуск..."),
            _ => self.t("Start Public Tunnel", "Публічний тунель"),
        };
        let host_only = self.room_state.host_only_control;
        let media_summary = self.host_media_summary.clone().unwrap_or_else(|| {
            self.t("No movie selected yet", "Фільм ще не вибрано")
                .to_string()
        });

        let mut container = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(c(STATUS_OK)))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(format!("Port :{}", info.port)),
                            ),
                    )
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(c(BORDER_ACTIVE))
                            .bg(c(BG))
                            .text_xs()
                            .text_color(c(ACCENT))
                            .child(format!("PIN {}", info.room_pin)),
                    ),
            )
            .child(
                div()
                    .id("host-pick-movie")
                    .py(px(7.0))
                    .rounded(px(4.0))
                    .bg(c(ACCENT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(c(BG))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(ACCENT_HOVER)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_host_movie_picker();
                        cx.notify();
                    }))
                    .child(self.t("Open Movie...", "Відкрити фільм...")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(c(TEXT_SECONDARY))
                    .truncate()
                    .child(media_summary),
            )
            .child(
                div()
                    .pt(px(6.0))
                    .border_t_1()
                    .border_color(c(BORDER))
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .child(self.t("LAN Invite Link", "Посилання LAN")),
            )
            .child(
                div()
                    .id("copy-lan")
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(BORDER))
                    .bg(c(ELEVATED))
                    .text_xs()
                    .text_color(c(TEXT_PRIMARY))
                    .truncate()
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(ACCENT)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(lan_url_copy.clone()));
                        this.status_text = this
                            .t("Copied LAN link!", "LAN-лінк скопійовано!")
                            .to_string();
                        cx.notify();
                    }))
                    .child(self.t("Copy LAN Link", "Копіювати LAN-лінк")),
            )
            .child(
                div()
                    .id("toggle-tunnel")
                    .py(px(6.0))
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
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(host) = &this.host {
                            if matches!(this.host_tunnel, TunnelStatus::Active { .. }) {
                                host.send(HostCommand::StopTunnel);
                            } else {
                                host.send(HostCommand::StartTunnel);
                            }
                        }
                        cx.notify();
                    }))
                    .child(tunnel_btn_label),
            );

        if let Some(t_url) = tunnel_copy {
            container = container.child(
                div()
                    .id("copy-tunnel")
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(ACCENT))
                    .bg(c(ACCENT_SOFT))
                    .text_xs()
                    .text_color(c(ACCENT))
                    .truncate()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(t_url.clone()));
                        this.status_text = this
                            .t("Copied Tunnel link!", "Лінк тунелю скопійовано!")
                            .to_string();
                        cx.notify();
                    }))
                    .child(self.t("Copy Tunnel Link", "Копіювати тунель-лінк")),
            );
        }

        container
            .child(
                div()
                    .id("toggle-host-only")
                    .px(px(8.0))
                    .py(px(6.0))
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
                            .child(self.t("Control Policy", "Хто керує")),
                    )
                    .child(
                        div()
                            .text_color(c(if host_only { ACCENT } else { STATUS_OK }))
                            .child(if host_only {
                                self.t("Host only", "Лише хост")
                            } else {
                                self.t("Everyone", "Усі")
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("mode-cinema")
                            .flex_1()
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(c(if self.room_state.mode == RoomMode::Cinema {
                                ACCENT
                            } else {
                                BORDER
                            }))
                            .bg(c(if self.room_state.mode == RoomMode::Cinema {
                                ACCENT_SOFT
                            } else {
                                ELEVATED
                            }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(c(if self.room_state.mode == RoomMode::Cinema {
                                ACCENT
                            } else {
                                TEXT_SECONDARY
                            }))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(host) = &this.host {
                                    host.send(HostCommand::SetMode(RoomMode::Cinema));
                                }
                                cx.notify();
                            }))
                            .child(self.t("Cinema", "Кіно")),
                    )
                    .child(
                        div()
                            .id("mode-screen")
                            .flex_1()
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(c(if self.room_state.mode == RoomMode::Screen {
                                ACCENT
                            } else {
                                BORDER
                            }))
                            .bg(c(if self.room_state.mode == RoomMode::Screen {
                                ACCENT_SOFT
                            } else {
                                ELEVATED
                            }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(c(if self.room_state.mode == RoomMode::Screen {
                                ACCENT
                            } else {
                                TEXT_SECONDARY
                            }))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(host) = &this.host {
                                    host.send(HostCommand::SetMode(RoomMode::Screen));
                                }
                                cx.notify();
                            }))
                            .child(self.t("Screen", "Екран")),
                    ),
            )
            .child(
                div()
                    .id("host-stop")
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
                    .hover(|s| s.text_color(c(STATUS_ERR)).border_color(c(STATUS_ERR)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.stop_hosting();
                        cx.notify();
                    }))
                    .child(self.t("Stop Host Server", "Зупинити хост")),
            )
    }

    fn render_rooms_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
                        this.connect();
                        cx.notify();
                    }))
                    .child(room.label.clone()),
            );
        }

        let action_btn = if self.authenticated {
            div()
                .id("btn-leave")
                .py(px(7.0))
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
                    this.disconnect();
                    cx.notify();
                }))
                .child(self.t("Leave Room", "Вийти з кімнати"))
        } else {
            div()
                .id("btn-connect")
                .py(px(7.0))
                .rounded(px(4.0))
                .bg(c(ACCENT))
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(c(BG))
                .cursor_pointer()
                .hover(|s| s.bg(c(ACCENT_HOVER)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.active_input = None;
                    this.connect();
                    cx.notify();
                }))
                .child(self.t("Connect to Room", "Увійти в кімнату"))
        };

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
                self.t("Room PIN (optional)", "PIN кімнати (опц.)"),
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
            .child(action_btn)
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

    fn render_people_tab(&self) -> impl IntoElement {
        let mut list = div().flex().flex_col().gap(px(6.0));
        if self.participants.is_empty() {
            list = list.child(
                div()
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .child(self.t("No participants yet", "Поки нікого немає")),
            );
        } else {
            for p in &self.participants {
                let dot = match p.sync_status {
                    SyncStatus::Synced => STATUS_OK,
                    SyncStatus::Buffering => STATUS_WARN,
                    SyncStatus::Drifting => STATUS_ERR,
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
                list = list.child(
                    div()
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(c(BORDER))
                        .bg(c(ELEVATED))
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
        }
        list
    }

    fn render_tracks_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
                            .border_color(c(if selected { ACCENT } else { BORDER }))
                            .bg(c(if selected { ACCENT_SOFT } else { ELEVATED }))
                            .text_xs()
                            .text_color(c(if selected { ACCENT } else { TEXT_SECONDARY }))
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
                            .border_color(c(if selected { ACCENT } else { BORDER }))
                            .bg(c(if selected { ACCENT_SOFT } else { ELEVATED }))
                            .text_xs()
                            .text_color(c(if selected { ACCENT } else { TEXT_SECONDARY }))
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
            .gap(px(10.0))
            .child(
                div()
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .child(self.t("Audio Tracks (local)", "Аудіодоріжки (локально)")),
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
                        this.load_external_subtitle();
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

    fn render_stats_tab(&self) -> impl IntoElement {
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

        div()
            .flex()
            .flex_col()
            .child(self.stat_row(self.t("Resolution", "Роздільність"), res))
            .child(self.stat_row("FPS", fps))
            .child(self.stat_row(self.t("HW Decode", "GPU декод"), hw))
            .child(self.stat_row(
                self.t("Buffer Cache", "Буфер"),
                format!("{:.1} s", snap.cache_duration),
            ))
            .child(self.stat_row("Ping", ping))
            .child(self.stat_row(
                self.t("Sync Drift", "Розсинхрон"),
                format!("{:+} ms", self.last_drift_ms),
            ))
            .child(self.stat_row(
                self.t("NTP Offset", "Зсув NTP"),
                format!("{:+} ms", self.sync_engine.clock_offset_ms),
            ))
    }

    fn render_settings_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mpv_label = self
            .mpv_path
            .clone()
            .unwrap_or_else(|| self.t("Not found", "Не знайдено").to_string());

        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .id("pref-hwdec")
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(BORDER))
                    .bg(c(ELEVATED))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.config.hwdec_enabled = !this.config.hwdec_enabled;
                        this.config.save();
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_PRIMARY))
                            .child(self.t("Hardware Decoding", "Апаратне декодування")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(if self.config.hwdec_enabled {
                                STATUS_OK
                            } else {
                                TEXT_MUTED
                            }))
                            .child(if self.config.hwdec_enabled {
                                "ON"
                            } else {
                                "OFF"
                            }),
                    ),
            )
            .child(div().text_xs().text_color(c(TEXT_MUTED)).child("mpv.exe"))
            .child(
                div()
                    .text_xs()
                    .text_color(c(TEXT_SECONDARY))
                    .truncate()
                    .child(mpv_label),
            )
            .child(
                div()
                    .id("pick-mpv")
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
                        this.pick_mpv_binary();
                        cx.notify();
                    }))
                    .child(self.t("Select mpv.exe...", "Вибрати mpv.exe...")),
            )
    }

    fn render_transport(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let target = self.current_target_time();
        let dur = self.mpv.snapshot.duration.max(0.0);
        let progress = if dur > 0.0 {
            (target / dur).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let buffered = if dur > 0.0 {
            ((target + self.mpv.snapshot.cache_duration) / dur).clamp(0.0, 1.0)
        } else {
            0.0
        };

        div()
            .h(px(TRANSPORT_HEIGHT))
            .w_full()
            .bg(c(SURFACE))
            .border_t_1()
            .border_color(c(BORDER))
            .flex()
            .flex_col()
            .justify_between()
            .px(px(14.0))
            .py(px(8.0))
            // Thin progress + buffer bar
            .child(
                div()
                    .w_full()
                    .h(px(5.0))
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
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .h_full()
                            .rounded_full()
                            .bg(c(ACCENT))
                            .w(gpui::relative(progress as f32)),
                    ),
            )
            // Control buttons row
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("btn-play")
                                    .px(px(10.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .bg(c(ACCENT))
                                    .text_xs()
                                    .text_color(c(BG))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(c(ACCENT_HOVER)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = if this.room_state.is_playing {
                                            PlaybackAction::Pause
                                        } else {
                                            PlaybackAction::Play
                                        };
                                        this.send_control(next, this.current_target_time());
                                        cx.notify();
                                    }))
                                    .child(if self.room_state.is_playing {
                                        self.t("Pause", "Пауза")
                                    } else {
                                        self.t("Play", "Грати")
                                    }),
                            )
                            .child(
                                div()
                                    .id("btn-back10")
                                    .px(px(7.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(c(BORDER))
                                    .bg(c(ELEVATED))
                                    .text_xs()
                                    .text_color(c(TEXT_SECONDARY))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_control(
                                            PlaybackAction::Seek,
                                            (this.current_target_time() - 10.0).max(0.0),
                                        );
                                        cx.notify();
                                    }))
                                    .child("-10s"),
                            )
                            .child(
                                div()
                                    .id("btn-fwd10")
                                    .px(px(7.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(c(BORDER))
                                    .bg(c(ELEVATED))
                                    .text_xs()
                                    .text_color(c(TEXT_SECONDARY))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_control(
                                            PlaybackAction::Seek,
                                            this.current_target_time() + 10.0,
                                        );
                                        cx.notify();
                                    }))
                                    .child("+10s"),
                            )
                            .child(
                                div()
                                    .pl(px(6.0))
                                    .text_xs()
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(format!(
                                        "{} / {}",
                                        format_timecode(target),
                                        format_timecode(dur)
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("btn-goto")
                                    .px(px(7.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(c(BORDER))
                                    .bg(c(ELEVATED))
                                    .text_xs()
                                    .text_color(c(TEXT_SECONDARY))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.jump_modal_open = true;
                                        this.active_input = Some(TextFieldTarget::JumpTime);
                                        window.focus(&this.focus_handle, cx);
                                        cx.notify();
                                    }))
                                    .child("Ctrl+G"),
                            )
                            .child(
                                div()
                                    .id("btn-mute")
                                    .px(px(7.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(c(BORDER))
                                    .bg(c(ELEVATED))
                                    .text_xs()
                                    .text_color(c(if self.config.muted {
                                        ACCENT
                                    } else {
                                        TEXT_SECONDARY
                                    }))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.config.muted = !this.config.muted;
                                        this.config.save();
                                        this.mpv.set_volume(this.effective_volume());
                                        cx.notify();
                                    }))
                                    .child(if self.config.muted {
                                        "Muted".to_string()
                                    } else {
                                        format!("{}%", self.config.volume.round() as u32)
                                    }),
                            )
                            .child(
                                div()
                                    .id("btn-fs")
                                    .px(px(7.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(c(BORDER))
                                    .bg(c(ELEVATED))
                                    .text_xs()
                                    .text_color(c(TEXT_SECONDARY))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.is_fullscreen = !this.is_fullscreen;
                                        window.toggle_fullscreen();
                                        cx.notify();
                                    }))
                                    .child("FS"),
                            ),
                    ),
            )
    }

    fn render_status_bar(&self) -> impl IntoElement {
        let mode_label = match self.room_state.mode {
            RoomMode::Cinema => self.t("Cinema", "Кіно"),
            RoomMode::Screen => self.t("Screen Share", "Екран"),
        };
        let hw = self.mpv.snapshot.hwdec.as_deref().unwrap_or("—");
        let ping = self
            .sync_engine
            .best_rtt_ms
            .map(|v| format!("{v} ms"))
            .unwrap_or_else(|| "—".into());

        div()
            .h(px(STATUS_BAR_HEIGHT))
            .w_full()
            .bg(c(BG))
            .border_t_1()
            .border_color(c(BORDER))
            .px(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .text_xs()
            .text_color(c(TEXT_MUTED))
            .child(format!(
                "{mode_label}  ·  hwdec: {hw}  ·  {}",
                self.status_text
            ))
            .child(format!(
                "cache: {:.1}s  ·  ping: {ping}  ·  drift: {:+}ms",
                self.mpv.snapshot.cache_duration, self.last_drift_ms
            ))
    }

    fn render_stage(&self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.jump_modal_open {
            return div()
                .flex_1()
                .bg(c(BG))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(340.0))
                        .p(px(16.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(c(BORDER_ACTIVE))
                        .bg(c(SURFACE))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_sm()
                                .text_color(c(TEXT_PRIMARY))
                                .child(self.t("Jump to Time", "Перейти до часу")),
                        )
                        .child(self.render_input_box(
                            "input-jump",
                            self.t(
                                "Format: 1:45:00, 12:30 or seconds",
                                "Формат: 1:45:00, 12:30 або секунди",
                            ),
                            &self.jump_input,
                            "1:45:00",
                            TextFieldTarget::JumpTime,
                            cx,
                        ))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("jump-cancel")
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(4.0))
                                        .border_1()
                                        .border_color(c(BORDER))
                                        .text_xs()
                                        .text_color(c(TEXT_SECONDARY))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.jump_modal_open = false;
                                            this.active_input = None;
                                            cx.notify();
                                        }))
                                        .child(self.t("Cancel", "Скасувати")),
                                )
                                .child(
                                    div()
                                        .id("jump-go")
                                        .px(px(12.0))
                                        .py(px(5.0))
                                        .rounded(px(4.0))
                                        .bg(c(ACCENT))
                                        .text_xs()
                                        .text_color(c(BG))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(sec) =
                                                parse_timestamp_input(&this.jump_input)
                                            {
                                                this.send_control(PlaybackAction::Seek, sec);
                                            }
                                            this.jump_input.clear();
                                            this.jump_modal_open = false;
                                            this.active_input = None;
                                            cx.notify();
                                        }))
                                        .child(self.t("Jump", "Перейти")),
                                ),
                        ),
                );
        }

        if self.authenticated && self.room_state.mode == RoomMode::Screen {
            let invite = self.invite_url.clone().unwrap_or_default();
            return div()
                .flex_1()
                .bg(c(BG))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .p(px(20.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(c(BORDER))
                        .bg(c(SURFACE))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div().text_sm().text_color(c(TEXT_PRIMARY)).child(
                                self.t("Screen Share is active", "Активна трансляція екрана"),
                            ),
                        )
                        .child(div().text_xs().text_color(c(TEXT_SECONDARY)).child(self.t(
                            "Watch the 60fps WebRTC stream directly in your browser.",
                            "Дивіться WebRTC-потік 60fps прямо у браузері.",
                        )))
                        .child(
                            div()
                                .id("open-browser")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(4.0))
                                .bg(c(ACCENT))
                                .text_xs()
                                .text_color(c(BG))
                                .cursor_pointer()
                                .on_click(cx.listener(move |_, _, _, _| {
                                    if !invite.is_empty() {
                                        let _ = open::that(&invite);
                                    }
                                }))
                                .child(self.t("Open in Browser", "Відкрити у браузері")),
                        ),
                );
        }

        if self.mpv.is_running() {
            // Pure dark canvas behind the embedded Win32 mpv child HWND.
            return div().flex_1().bg(c(BG));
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
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_sm()
                            .text_color(c(TEXT_PRIMARY))
                            .child("CineCast GPUI Desktop"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_SECONDARY))
                            .child(self.status_text.clone()),
                    ),
            )
    }
}

impl Render for CineCastApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hwnd = extract_hwnd(window);
        self.tick_workers(hwnd);

        // Keep embedded mpv child HWND tightly synced to the reserved video rect.
        if self.mpv.is_running()
            && !self.jump_modal_open
            && self.room_state.mode == RoomMode::Cinema
        {
            let size = window.viewport_size();
            let scale = window.scale_factor();
            let left = if self.config.sidebar_open {
                SIDEBAR_WIDTH
            } else {
                0.0
            };
            let top = TITLEBAR_HEIGHT;
            let width = (f32::from(size.width) - left).max(1.0);
            let height =
                (f32::from(size.height) - TITLEBAR_HEIGHT - TRANSPORT_HEIGHT - STATUS_BAR_HEIGHT)
                    .max(1.0);

            self.mpv.update_bounds(
                (left * scale) as i32,
                (top * scale) as i32,
                (width * scale) as i32,
                (height * scale) as i32,
            );
        }

        let mut middle = div().flex_1().w_full().flex().overflow_hidden();
        if self.config.sidebar_open {
            middle = middle.child(self.render_sidebar(cx));
        }
        middle = middle.child(self.render_stage(cx));

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .w_full()
            .h_full()
            .bg(c(BG))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(self.render_titlebar(cx))
            .child(middle)
            .child(self.render_transport(cx))
            .child(self.render_status_bar())
    }
}

impl Drop for CineCastApp {
    fn drop(&mut self) {
        self.mpv.stop();
        if let Some(host) = self.host.take() {
            host.shutdown();
        }
    }
}

fn extract_hwnd(window: &Window) -> Option<isize> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}

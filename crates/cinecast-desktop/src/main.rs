mod mpv_embed;
mod protocol;
mod ws_client;

use std::{
    sync::mpsc as std_mpsc,
    time::{Duration, Instant},
};

use eframe::egui::{self, Color32, RichText, Stroke};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::{
    mpv_embed::{resolve_mpv_binary, MpvEmbed},
    protocol::{format_timecode, parse_room_url, PlaybackAction, RoomState},
    ws_client::{WsCommand, WsEvent, WsWorker},
};

const BG: Color32 = Color32::from_rgb(11, 12, 14); // #0B0C0E
const SURFACE: Color32 = Color32::from_rgb(20, 22, 26); // #14161A
const BORDER: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 20);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(237, 237, 239); // #EDEDEF
const TEXT_SECONDARY: Color32 = Color32::from_rgb(148, 153, 166); // #9499A6
const ACCENT: Color32 = Color32::from_rgb(229, 148, 60); // #E5943C
const STATUS_OK: Color32 = Color32::from_rgb(34, 197, 94);
const STATUS_WARN: Color32 = Color32::from_rgb(234, 179, 8);

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("CineCast Rust Native (Experimental)")
            .with_inner_size([1200.0, 720.0])
            .with_min_inner_size([840.0, 500.0]),
        ..Default::default()
    };

    eframe::run_native(
        "CineCast Rust Native",
        options,
        Box::new(|cc| {
            configure_theme(&cc.egui_ctx);
            Ok(Box::new(CineCastApp::new()))
        }),
    )
}

fn configure_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG;
    visuals.panel_fill = SURFACE;
    visuals.extreme_bg_color = BG;
    visuals.selection.bg_fill = ACCENT;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(4);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(4);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(4);
    ctx.set_visuals(visuals);
}

struct CineCastApp {
    url_input: String,
    pin_input: String,
    name_input: String,

    connected: bool,
    authenticated: bool,
    status_text: String,
    base_url: Option<String>,
    stream_token: Option<String>,
    ping_ms: Option<u32>,
    room_state: RoomState,
    duration: f64,
    local_time: f64,
    volume: f32,
    muted: bool,

    ws: Option<WsWorker>,
    ws_rx: Option<std_mpsc::Receiver<WsEvent>>,
    mpv: MpvEmbed,
    mpv_path: Option<String>,
    loaded_revision: u64,
    last_sync_push: Instant,
}

impl CineCastApp {
    fn new() -> Self {
        let mpv_path = resolve_mpv_binary();
        let status_text = match &mpv_path {
            Some(p) => format!("mpv ready: {p}"),
            None => "mpv.exe not found (install shinchiro.mpv or set CINECAST_MPV)".to_string(),
        };

        Self {
            url_input: "http://127.0.0.1:38420".to_string(),
            pin_input: String::new(),
            name_input: "RustClient".to_string(),
            connected: false,
            authenticated: false,
            status_text,
            base_url: None,
            stream_token: None,
            ping_ms: None,
            room_state: RoomState::default(),
            duration: 0.0,
            local_time: 0.0,
            volume: 80.0,
            muted: false,
            ws: None,
            ws_rx: None,
            mpv: MpvEmbed::new(),
            mpv_path,
            loaded_revision: 0,
            last_sync_push: Instant::now(),
        }
    }

    fn connect(&mut self) {
        let Some(parsed) = parse_room_url(&self.url_input) else {
            self.status_text = "Invalid room URL".to_string();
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
            self.status_text = "Provide ?key=... in URL or 4-digit PIN".to_string();
            return;
        }

        self.disconnect();
        let ws_url = parsed.ws_url();
        let (worker, rx) =
            WsWorker::spawn(ws_url, parsed.key, pin, self.name_input.trim().to_string());
        self.base_url = Some(parsed.base_url);
        self.ws = Some(worker);
        self.ws_rx = Some(rx);
        self.status_text = "Connecting...".to_string();
    }

    fn disconnect(&mut self) {
        self.mpv.stop();
        self.ws = None;
        self.ws_rx = None;
        self.connected = false;
        self.authenticated = false;
        self.stream_token = None;
        self.loaded_revision = 0;
    }

    fn send_control(&mut self, action: PlaybackAction, media_time: f64) {
        if let Some(ws) = &self.ws {
            ws.send(WsCommand::PlaybackControl { action, media_time });
        }
    }

    fn process_events(&mut self, parent_hwnd: Option<isize>) {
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
                    self.status_text = "Connected, authenticating...".to_string();
                }
                WsEvent::Disconnected(reason) => {
                    self.connected = false;
                    self.authenticated = false;
                    self.status_text = format!("Disconnected: {reason}");
                }
                WsEvent::Welcome {
                    stream_token,
                    state,
                } => {
                    self.authenticated = true;
                    self.stream_token = Some(stream_token);
                    self.room_state = state;
                    self.status_text = "Joined room (Direct HTTP Range -> mpv)".to_string();
                }
                WsEvent::RoomState(state) => {
                    self.room_state = state;
                }
                WsEvent::Pong { ping_ms } => {
                    self.ping_ms = Some(ping_ms);
                }
                WsEvent::Error(msg) => {
                    self.status_text = format!("Error: {msg}");
                }
            }
        }

        // Open embedded mpv inside our native window whenever media revision updates.
        if self.authenticated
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
                let start = self.room_state.projected_time_now();
                if let Err(err) = self.mpv.open_embedded(
                    mpv_path,
                    hwnd,
                    &stream_url,
                    start,
                    !self.room_state.is_playing,
                    if self.muted { 0.0 } else { self.volume as f64 },
                ) {
                    self.status_text = format!("mpv error: {err}");
                } else {
                    self.loaded_revision = self.room_state.media_revision;
                    self.status_text = format!(
                        "Playing directly via mpv: {}",
                        self.room_state.media_title.as_deref().unwrap_or("Media")
                    );
                }
            }
        }

        // Push periodic sync state to embedded mpv.
        if self.mpv.is_running() && self.last_sync_push.elapsed() >= Duration::from_millis(500) {
            self.last_sync_push = Instant::now();
            let target = self.room_state.projected_time_now();
            self.local_time = target;
            self.mpv.sync(!self.room_state.is_playing, target);
            self.mpv
                .set_volume(if self.muted { 0.0 } else { self.volume as f64 });
        }
    }
}

impl eframe::App for CineCastApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let parent_hwnd = extract_hwnd(frame);
        self.process_events(parent_hwnd);

        // Top control bar
        egui::TopBottomPanel::top("top_bar")
            .exact_height(46.0)
            .frame(
                egui::Frame::NONE
                    .fill(SURFACE)
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let dot_color = if self.authenticated {
                        STATUS_OK
                    } else {
                        STATUS_WARN
                    };
                    ui.label(RichText::new("●").color(dot_color));
                    ui.label(RichText::new("CineCast").strong().color(TEXT_PRIMARY));
                    ui.label(
                        RichText::new("RUST NATIVE EXP")
                            .monospace()
                            .size(10.0)
                            .color(ACCENT),
                    );
                    ui.separator();

                    ui.add(
                        egui::TextEdit::singleline(&mut self.url_input)
                            .hint_text("http://127.0.0.1:38420/?key=...")
                            .desired_width(260.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pin_input)
                            .hint_text("PIN")
                            .desired_width(54.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.name_input)
                            .hint_text("Name")
                            .desired_width(90.0),
                    );

                    if self.authenticated {
                        if ui.button("Leave").clicked() {
                            self.disconnect();
                        }
                    } else if ui
                        .button(RichText::new("Connect").color(Color32::from_rgb(11, 12, 14)))
                        .clicked()
                    {
                        self.connect();
                    }

                    if let Some(ping) = self.ping_ms {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{ping} ms"))
                                    .monospace()
                                    .color(TEXT_SECONDARY),
                            );
                        });
                    }
                });
            });

        // Bottom transport bar
        egui::TopBottomPanel::bottom("transport_bar")
            .exact_height(56.0)
            .frame(
                egui::Frame::NONE
                    .fill(SURFACE)
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ctx, |ui| {
                let target = self.room_state.projected_time_now();
                ui.horizontal(|ui| {
                    let play_label = if self.room_state.is_playing {
                        "Pause"
                    } else {
                        "Play"
                    };
                    if ui.button(play_label).clicked() {
                        let next = if self.room_state.is_playing {
                            PlaybackAction::Pause
                        } else {
                            PlaybackAction::Play
                        };
                        self.send_control(next, target);
                    }
                    if ui.button("-10s").clicked() {
                        self.send_control(PlaybackAction::Seek, (target - 10.0).max(0.0));
                    }
                    if ui.button("+10s").clicked() {
                        self.send_control(PlaybackAction::Seek, target + 10.0);
                    }

                    ui.label(
                        RichText::new(format!(
                            "{} / {}",
                            format_timecode(target),
                            format_timecode(self.duration)
                        ))
                        .monospace()
                        .color(TEXT_PRIMARY),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(egui::Slider::new(&mut self.volume, 0.0..=100.0).show_value(true));
                        let mute_label = if self.muted { "Unmute" } else { "Mute" };
                        if ui.button(mute_label).clicked() {
                            self.muted = !self.muted;
                        }
                    });
                });
            });

        // Central video viewport (hosts embedded mpv child HWND)
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap();
                let ppp = ctx.pixels_per_point();
                if self.mpv.is_running() {
                    self.mpv.update_bounds(
                        (rect.min.x * ppp) as i32,
                        (rect.min.y * ppp) as i32,
                        (rect.width() * ppp) as i32,
                        (rect.height() * ppp) as i32,
                    );
                } else {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(rect.height() * 0.38);
                            ui.label(
                                RichText::new("Pure Rust Desktop Prototype (egui + embedded mpv)")
                                    .size(14.0)
                                    .color(TEXT_PRIMARY),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(&self.status_text)
                                    .size(12.0)
                                    .color(TEXT_SECONDARY),
                            );
                        });
                    });
                }
            });

        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.mpv.stop();
    }
}

fn extract_hwnd(frame: &eframe::Frame) -> Option<isize> {
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}

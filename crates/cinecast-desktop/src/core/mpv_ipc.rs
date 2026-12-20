use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::Duration,
};

use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Sub,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MpvTrack {
    pub id: i64,
    pub kind: TrackKind,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub codec: Option<String>,
    pub selected: bool,
}

impl MpvTrack {
    pub fn display_label(&self) -> String {
        let mut parts = Vec::new();
        if let Some(title) = &self.title {
            if !title.is_empty() {
                parts.push(title.clone());
            }
        }
        if let Some(lang) = &self.lang {
            if !lang.is_empty() {
                parts.push(lang.to_uppercase());
            }
        }
        if let Some(codec) = &self.codec {
            if !codec.is_empty() {
                parts.push(codec.to_uppercase());
            }
        }
        if parts.is_empty() {
            format!("Track #{}", self.id)
        } else {
            parts.join(" · ")
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MpvSnapshot {
    pub time_pos: f64,
    pub duration: f64,
    pub paused: bool,
    pub cache_duration: f64,
    pub hwdec: Option<String>,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub tracks: Vec<MpvTrack>,
}

#[derive(Debug, Clone)]
pub enum MpvEvent {
    Ready,
    TimePos(f64),
    Duration(f64),
    Paused(bool),
    CacheDuration(f64),
    Hwdec(Option<String>),
    VideoWidth(u32),
    VideoHeight(u32),
    Fps(f64),
    TrackList(Vec<MpvTrack>),
    Exited,
}

pub struct MpvIpc {
    child: Option<Child>,
    cmd_tx: Option<mpsc::Sender<String>>,
    ev_rx: Option<mpsc::Receiver<MpvEvent>>,
    running: Arc<AtomicBool>,
    child_hwnd: Option<isize>,
    last_bounds: Option<(i32, i32, i32, i32)>,
    pub snapshot: MpvSnapshot,
}

impl Default for MpvIpc {
    fn default() -> Self {
        Self::new()
    }
}

impl MpvIpc {
    pub fn new() -> Self {
        Self {
            child: None,
            cmd_tx: None,
            ev_rx: None,
            running: Arc::new(AtomicBool::new(false)),
            child_hwnd: None,
            last_bounds: None,
            snapshot: MpvSnapshot::default(),
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open_embedded(
        &mut self,
        mpv_path: &str,
        parent_hwnd: isize,
        stream_url: &str,
        start_time: f64,
        paused: bool,
        volume: f64,
        hwdec_enabled: bool,
    ) -> Result<(), String> {
        self.stop();

        let pipe_name = format!(r"\\.\pipe\cinecast-gpui-mpv-{}", Uuid::new_v4().simple());
        let hwdec_arg = if hwdec_enabled {
            "--hwdec=auto-safe"
        } else {
            "--hwdec=no"
        };

        let mut cmd = Command::new(mpv_path);
        cmd.args([
            &format!("--wid={parent_hwnd}"),
            "--no-border",
            "--no-osc",
            "--no-osd-bar",
            "--force-window=yes",
            "--keep-open=yes",
            hwdec_arg,
            "--demuxer-max-bytes=180MiB",
            "--demuxer-readahead-secs=35",
            &format!("--volume={}", volume.clamp(0.0, 100.0).round()),
            &format!("--input-ipc-server={pipe_name}"),
        ]);
        if paused {
            cmd.arg("--pause=yes");
        }
        if start_time > 0.5 {
            cmd.arg(format!("--start={start_time:.2}"));
        }
        cmd.arg(stream_url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }

        let child = cmd.spawn().map_err(|e| format!("spawn mpv failed: {e}"))?;
        let (cmd_tx, cmd_rx) = mpsc::channel::<String>();
        let (ev_tx, ev_rx) = mpsc::channel::<MpvEvent>();
        let running = Arc::new(AtomicBool::new(true));
        let running_clone = Arc::clone(&running);

        thread::spawn(move || {
            let mut connected_pipe = None;
            for _ in 0..80 {
                if let Ok(pipe) = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&pipe_name)
                {
                    connected_pipe = Some(pipe);
                    break;
                }
                thread::sleep(Duration::from_millis(80));
            }

            let Some(mut writer) = connected_pipe else {
                running_clone.store(false, Ordering::Relaxed);
                let _ = ev_tx.send(MpvEvent::Exited);
                return;
            };

            let Ok(reader_file) = writer.try_clone() else {
                running_clone.store(false, Ordering::Relaxed);
                let _ = ev_tx.send(MpvEvent::Exited);
                return;
            };

            let ev_tx_reader = ev_tx.clone();
            let running_reader = Arc::clone(&running_clone);
            thread::spawn(move || {
                let reader = BufReader::new(reader_file);
                for line in reader.lines().map_while(Result::ok) {
                    if let Some(ev) = parse_mpv_ipc_line(&line) {
                        if ev_tx_reader.send(ev).is_err() {
                            break;
                        }
                    }
                }
                running_reader.store(false, Ordering::Relaxed);
                let _ = ev_tx_reader.send(MpvEvent::Exited);
            });

            // Subscribe to live player properties for bidirectional sync & telemetry.
            for (id, prop) in [
                (1, "time-pos"),
                (2, "duration"),
                (3, "pause"),
                (4, "demuxer-cache-duration"),
                (5, "hwdec-current"),
                (6, "video-params/w"),
                (7, "video-params/h"),
                (8, "estimated-vf-fps"),
                (9, "track-list"),
            ] {
                let payload = json!({ "command": ["observe_property", id, prop] });
                if let Ok(line) = serde_json::to_string(&payload) {
                    let _ = writer.write_all(format!("{line}\n").as_bytes());
                }
            }
            let _ = ev_tx.send(MpvEvent::Ready);

            while let Ok(line) = cmd_rx.recv() {
                if writer.write_all(line.as_bytes()).is_err() {
                    break;
                }
            }
            running_clone.store(false, Ordering::Relaxed);
        });

        self.child = Some(child);
        self.cmd_tx = Some(cmd_tx);
        self.ev_rx = Some(ev_rx);
        self.running = running;
        self.child_hwnd = Some(parent_hwnd);
        self.last_bounds = None;
        self.snapshot = MpvSnapshot::default();
        Ok(())
    }

    /// Drains pending IPC events and updates `self.snapshot`. Returns true if any state changed.
    pub fn poll_events(&mut self) -> bool {
        let mut changed = false;
        let mut exited = false;
        if let Some(rx) = &self.ev_rx {
            while let Ok(ev) = rx.try_recv() {
                changed = true;
                match ev {
                    MpvEvent::Ready => {}
                    MpvEvent::TimePos(v) => self.snapshot.time_pos = v.max(0.0),
                    MpvEvent::Duration(v) => self.snapshot.duration = v.max(0.0),
                    MpvEvent::Paused(v) => self.snapshot.paused = v,
                    MpvEvent::CacheDuration(v) => self.snapshot.cache_duration = v.max(0.0),
                    MpvEvent::Hwdec(v) => self.snapshot.hwdec = v,
                    MpvEvent::VideoWidth(v) => self.snapshot.width = v,
                    MpvEvent::VideoHeight(v) => self.snapshot.height = v,
                    MpvEvent::Fps(v) => self.snapshot.fps = v.max(0.0),
                    MpvEvent::TrackList(tracks) => self.snapshot.tracks = tracks,
                    MpvEvent::Exited => {
                        exited = true;
                    }
                }
            }
        }
        if exited {
            self.running.store(false, Ordering::Relaxed);
        }
        changed
    }

    pub fn set_pause(&self, paused: bool) {
        self.send_json(json!(["set_property", "pause", paused]));
    }

    pub fn seek_absolute(&self, target_time: f64) {
        self.send_json(json!(["seek", target_time.max(0.0), "absolute"]));
    }

    pub fn set_speed(&self, speed: f64) {
        self.send_json(json!(["set_property", "speed", speed.clamp(0.5, 2.0)]));
    }

    pub fn set_volume(&self, volume: f64) {
        self.send_json(json!(["set_property", "volume", volume.clamp(0.0, 100.0)]));
    }

    pub fn set_audio_track(&self, id: Option<i64>) {
        match id {
            Some(tid) => self.send_json(json!(["set_property", "aid", tid])),
            None => self.send_json(json!(["set_property", "aid", "no"])),
        }
    }

    pub fn set_subtitle_track(&self, id: Option<i64>) {
        match id {
            Some(tid) => self.send_json(json!(["set_property", "sid", tid])),
            None => self.send_json(json!(["set_property", "sid", "no"])),
        }
    }

    pub fn add_external_subtitle(&self, path: &str) {
        self.send_json(json!(["sub-add", path, "select"]));
    }

    pub fn set_sub_delay(&self, delay_sec: f64) {
        self.send_json(json!(["set_property", "sub-delay", delay_sec]));
    }

    pub fn set_sub_scale(&self, scale: f64) {
        self.send_json(json!(["set_property", "sub-scale", scale.clamp(0.5, 2.0)]));
    }

    pub fn set_visible(&self, _visible: bool) {
        #[cfg(windows)]
        if let Some(parent) = self.child_hwnd {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                FindWindowExW, ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE,
            };
            unsafe {
                let child = FindWindowExW(
                    parent as _,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                );
                if !child.is_null() {
                    ShowWindow(child, if _visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
                }
            }
        }
    }

    pub fn update_bounds(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let next = (x, y, w.max(1), h.max(1));
        if self.last_bounds == Some(next) {
            return;
        }
        self.last_bounds = Some(next);

        #[cfg(windows)]
        if let Some(parent) = self.child_hwnd {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                FindWindowExW, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
            };
            unsafe {
                let child = FindWindowExW(
                    parent as _,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                );
                if !child.is_null() {
                    SetWindowPos(
                        child,
                        std::ptr::null_mut(),
                        next.0,
                        next.1,
                        next.2,
                        next.3,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }

    pub fn stop(&mut self) {
        self.send_json(json!(["quit"]));
        self.cmd_tx = None;
        self.ev_rx = None;
        self.running.store(false, Ordering::Relaxed);
        self.child_hwnd = None;
        self.last_bounds = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn send_json(&self, command: Value) {
        if let Some(tx) = &self.cmd_tx {
            if let Ok(line) = serde_json::to_string(&json!({ "command": command })) {
                let _ = tx.send(format!("{line}\n"));
            }
        }
    }
}

impl Drop for MpvIpc {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn parse_mpv_ipc_line(line: &str) -> Option<MpvEvent> {
    let v: Value = serde_json::from_str(line).ok()?;
    let event = v.get("event")?.as_str()?;
    if event != "property-change" {
        return None;
    }
    let name = v.get("name")?.as_str()?;
    let data = v.get("data")?;
    match name {
        "time-pos" => Some(MpvEvent::TimePos(data.as_f64()?)),
        "duration" => Some(MpvEvent::Duration(data.as_f64()?)),
        "pause" => Some(MpvEvent::Paused(data.as_bool()?)),
        "demuxer-cache-duration" => Some(MpvEvent::CacheDuration(data.as_f64()?)),
        "hwdec-current" => {
            let s = data.as_str().unwrap_or("no");
            if s.is_empty() || s == "no" {
                Some(MpvEvent::Hwdec(None))
            } else {
                Some(MpvEvent::Hwdec(Some(s.to_string())))
            }
        }
        "video-params/w" => Some(MpvEvent::VideoWidth(data.as_u64()? as u32)),
        "video-params/h" => Some(MpvEvent::VideoHeight(data.as_u64()? as u32)),
        "estimated-vf-fps" => Some(MpvEvent::Fps(data.as_f64()?)),
        "track-list" => Some(MpvEvent::TrackList(parse_track_list(data))),
        _ => None,
    }
}

pub fn parse_track_list(data: &Value) -> Vec<MpvTrack> {
    let Some(arr) = data.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_i64()?;
            let kind = match item.get("type")?.as_str()? {
                "video" => TrackKind::Video,
                "audio" => TrackKind::Audio,
                "sub" => TrackKind::Sub,
                _ => return None,
            };
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let lang = item
                .get("lang")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let codec = item
                .get("codec")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let selected = item
                .get("selected")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            Some(MpvTrack {
                id,
                kind,
                title,
                lang,
                codec,
                selected,
            })
        })
        .collect()
}

pub fn resolve_mpv_binary(override_path: Option<&str>) -> Option<String> {
    if let Some(p_str) = override_path {
        let p = PathBuf::from(p_str);
        if p.is_file() {
            return Some(p_str.to_string());
        }
    }

    if let Ok(env_path) = std::env::var("CINECAST_MPV") {
        let p = PathBuf::from(&env_path);
        if p.is_file() {
            return Some(env_path);
        }
    }

    for candidate in [
        r"C:\Program Files\MPV Player\mpv.exe",
        r"C:\Program Files\mpv\mpv.exe",
    ] {
        if PathBuf::from(candidate).is_file() {
            return Some(candidate.to_string());
        }
    }

    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(if cfg!(windows) { "mpv.exe" } else { "mpv" });
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mpv_track_list_and_properties() {
        let line = r#"{"event":"property-change","id":9,"name":"track-list","data":[{"id":1,"type":"video","codec":"hevc","selected":true},{"id":2,"type":"audio","lang":"ukr","title":"Dub","codec":"ac3","selected":true},{"id":3,"type":"sub","lang":"eng","codec":"subrip","selected":false}]}"#;
        let ev = parse_mpv_ipc_line(line).expect("parse event");
        match ev {
            MpvEvent::TrackList(tracks) => {
                assert_eq!(tracks.len(), 3);
                assert_eq!(tracks[1].kind, TrackKind::Audio);
                assert_eq!(tracks[1].display_label(), "Dub · UKR · AC3");
                assert_eq!(tracks[2].kind, TrackKind::Sub);
                assert_eq!(tracks[2].display_label(), "ENG · SUBRIP");
            }
            _ => panic!("expected track list"),
        }

        let hw = parse_mpv_ipc_line(
            r#"{"event":"property-change","id":5,"name":"hwdec-current","data":"d3d11va"}"#,
        );
        assert!(matches!(hw, Some(MpvEvent::Hwdec(Some(s))) if s == "d3d11va"));
    }
}

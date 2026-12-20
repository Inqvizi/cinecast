use std::{
    process::Stdio,
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    sync::{mpsc, RwLock},
};
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::{error::AppError, process::ProcessRegistry};

const ECHO_GUARD_DURATION: Duration = Duration::from_millis(350);

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MpvStatus {
    pub available: bool,
    pub running: bool,
    pub paused: bool,
    pub time_pos: f64,
    pub duration: f64,
    pub buffering: bool,
    pub speed: f64,
    pub volume: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MpvEventPayload {
    pub kind: &'static str,
    pub paused: bool,
    pub time_pos: f64,
    pub duration: f64,
    pub buffering: bool,
    pub speed: f64,
}

#[derive(Debug, PartialEq)]
pub enum MpvPropertyEvent {
    Pause(bool),
    TimePos(f64),
    Duration(f64),
    Buffering(bool),
    Speed(f64),
    Volume(f64),
}

struct MpvRuntime {
    status: MpvStatus,
    cmd_tx: Option<mpsc::UnboundedSender<String>>,
    last_remote_cmd: Option<Instant>,
    target: Option<String>,
}

pub struct MpvManager {
    runtime: RwLock<MpvRuntime>,
}

impl Default for MpvManager {
    fn default() -> Self {
        Self::new(false)
    }
}

impl MpvManager {
    pub fn new(available: bool) -> Self {
        Self {
            runtime: RwLock::new(MpvRuntime {
                status: MpvStatus { available, speed: 1.0, volume: 80.0, ..MpvStatus::default() },
                cmd_tx: None,
                last_remote_cmd: None,
                target: None,
            }),
        }
    }

    pub async fn status(&self) -> MpvStatus {
        let guard = self.runtime.read().await;
        guard.status.clone()
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn open(
        self: &std::sync::Arc<Self>,
        app_handle: AppHandle,
        mpv_path: &str,
        processes: &ProcessRegistry,
        target: String,
        title: String,
        start_time: f64,
        paused: bool,
        volume_0_100: f64,
    ) -> Result<MpvStatus, AppError> {
        self.stop(processes).await;

        let pipe_name = build_ipc_path();
        let mut cmd = Command::new(mpv_path);
        cmd.args([
            "--idle=yes",
            "--force-window=yes",
            "--keep-open=yes",
            "--hwdec=auto-safe",
            "--demuxer-max-bytes=150MiB",
            "--demuxer-readahead-secs=30",
        ]);
        cmd.arg(format!("--volume={}", volume_0_100.clamp(0.0, 100.0).round()));
        cmd.arg(format!("--title=CineCast - {title}"));
        cmd.arg(format!("--input-ipc-server={pipe_name}"));
        if paused {
            cmd.arg("--pause=yes");
        }
        if start_time > 0.5 {
            cmd.arg(format!("--start={start_time:.2}"));
        }
        cmd.arg(&target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        let child =
            cmd.spawn().map_err(|err| AppError::Internal(format!("failed to spawn mpv: {err}")))?;
        processes.register("mpv".into(), child).await;

        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<String>();
        let initial_status = {
            let mut guard = self.runtime.write().await;
            guard.cmd_tx = Some(cmd_tx);
            guard.last_remote_cmd = Some(Instant::now());
            guard.target = Some(target.clone());
            guard.status.running = true;
            guard.status.paused = paused;
            guard.status.time_pos = start_time.max(0.0);
            guard.status.buffering = false;
            guard.status.speed = 1.0;
            guard.status.volume = volume_0_100.clamp(0.0, 100.0);
            guard.status.clone()
        };

        info!(pipe = %pipe_name, target = %target, "spawned native mpv direct HTTP Range player");

        let manager = std::sync::Arc::clone(self);
        tokio::spawn(async move {
            run_ipc_loop(manager, app_handle, pipe_name, cmd_rx).await;
        });

        Ok(initial_status)
    }

    pub async fn sync(
        &self,
        paused: bool,
        seek_to: Option<f64>,
        speed: f64,
    ) -> Result<(), AppError> {
        let tx = {
            let mut guard = self.runtime.write().await;
            guard.last_remote_cmd = Some(Instant::now());
            guard.cmd_tx.clone()
        };

        let Some(sender) = tx else {
            return Ok(());
        };

        send_cmd(&sender, json!(["set_property", "pause", paused]));
        if let Some(t) = seek_to {
            send_cmd(&sender, json!(["seek", t.max(0.0), "absolute"]));
        }
        send_cmd(&sender, json!(["set_property", "speed", speed.clamp(0.5, 2.0)]));
        Ok(())
    }

    pub async fn set_volume(&self, volume_0_100: f64, muted: bool) -> Result<(), AppError> {
        let tx = {
            let mut guard = self.runtime.write().await;
            guard.status.volume = volume_0_100.clamp(0.0, 100.0);
            guard.cmd_tx.clone()
        };

        if let Some(sender) = tx {
            send_cmd(&sender, json!(["set_property", "volume", volume_0_100.clamp(0.0, 100.0)]));
            send_cmd(&sender, json!(["set_property", "mute", muted]));
        }
        Ok(())
    }

    pub async fn set_tracks(
        &self,
        audio_id: Option<i64>,
        sub_id: Option<i64>,
    ) -> Result<(), AppError> {
        let tx = {
            let guard = self.runtime.read().await;
            guard.cmd_tx.clone()
        };

        if let Some(sender) = tx {
            match audio_id {
                Some(aid) => send_cmd(&sender, json!(["set_property", "aid", aid])),
                None => send_cmd(&sender, json!(["set_property", "aid", "no"])),
            }
            match sub_id {
                Some(sid) => send_cmd(&sender, json!(["set_property", "sid", sid])),
                None => send_cmd(&sender, json!(["set_property", "sid", "no"])),
            }
        }
        Ok(())
    }

    pub async fn stop(&self, processes: &ProcessRegistry) {
        let tx = {
            let mut guard = self.runtime.write().await;
            guard.status.running = false;
            guard.status.buffering = false;
            guard.target = None;
            guard.cmd_tx.take()
        };

        if let Some(sender) = tx {
            send_cmd(&sender, json!(["quit"]));
        }
        processes.kill_by_key("mpv").await;
    }

    async fn handle_property_event(&self, app_handle: &AppHandle, ev: MpvPropertyEvent) {
        let payload = {
            let mut guard = self.runtime.write().await;
            let in_echo_guard =
                guard.last_remote_cmd.is_some_and(|t| t.elapsed() < ECHO_GUARD_DURATION);
            let mut kind: &'static str = "state";

            match ev {
                MpvPropertyEvent::Pause(p) => {
                    if guard.status.paused != p && !in_echo_guard {
                        kind = "user_pause";
                    }
                    guard.status.paused = p;
                }
                MpvPropertyEvent::TimePos(t) => {
                    let prev = guard.status.time_pos;
                    if (t - prev).abs() > 2.2 && !in_echo_guard {
                        kind = "user_seek";
                    }
                    guard.status.time_pos = t;
                }
                MpvPropertyEvent::Duration(d) => {
                    if d > 0.0 {
                        guard.status.duration = d;
                    }
                }
                MpvPropertyEvent::Buffering(b) => {
                    guard.status.buffering = b;
                }
                MpvPropertyEvent::Speed(s) => {
                    guard.status.speed = s;
                }
                MpvPropertyEvent::Volume(v) => {
                    guard.status.volume = v;
                }
            }

            MpvEventPayload {
                kind,
                paused: guard.status.paused,
                time_pos: guard.status.time_pos,
                duration: guard.status.duration,
                buffering: guard.status.buffering,
                speed: guard.status.speed,
            }
        };

        let _ = app_handle.emit("cinecast://mpv-event", payload);
    }

    async fn mark_closed(&self, app_handle: &AppHandle) {
        let payload = {
            let mut guard = self.runtime.write().await;
            guard.status.running = false;
            guard.status.buffering = false;
            guard.cmd_tx = None;
            guard.target = None;
            MpvEventPayload {
                kind: "closed",
                paused: guard.status.paused,
                time_pos: guard.status.time_pos,
                duration: guard.status.duration,
                buffering: false,
                speed: guard.status.speed,
            }
        };
        let _ = app_handle.emit("cinecast://mpv-event", payload);
    }
}

fn send_cmd(tx: &mpsc::UnboundedSender<String>, command: Value) {
    let payload = json!({ "command": command });
    if let Ok(line) = serde_json::to_string(&payload) {
        let _ = tx.send(format!("{line}\n"));
    }
}

fn build_ipc_path() -> String {
    let id = Uuid::new_v4().simple();
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\cinecast-mpv-{id}")
    }
    #[cfg(unix)]
    {
        format!("/tmp/cinecast-mpv-{id}.sock")
    }
}

pub fn parse_mpv_ipc_line(line: &str) -> Option<MpvPropertyEvent> {
    let v: Value = serde_json::from_str(line).ok()?;
    if v.get("event")?.as_str()? != "property-change" {
        return None;
    }
    let name = v.get("name")?.as_str()?;
    let data = v.get("data")?;
    match name {
        "pause" => Some(MpvPropertyEvent::Pause(data.as_bool()?)),
        "time-pos" => Some(MpvPropertyEvent::TimePos(data.as_f64()?)),
        "duration" => Some(MpvPropertyEvent::Duration(data.as_f64()?)),
        "paused-for-cache" => Some(MpvPropertyEvent::Buffering(data.as_bool()?)),
        "speed" => Some(MpvPropertyEvent::Speed(data.as_f64()?)),
        "volume" => Some(MpvPropertyEvent::Volume(data.as_f64()?)),
        _ => None,
    }
}

#[cfg(windows)]
async fn run_ipc_loop(
    manager: std::sync::Arc<MpvManager>,
    app_handle: AppHandle,
    pipe_name: String,
    cmd_rx: mpsc::UnboundedReceiver<String>,
) {
    use tokio::net::windows::named_pipe::ClientOptions;

    let mut client = None;
    for _ in 0..50 {
        match ClientOptions::new().open(&pipe_name) {
            Ok(c) => {
                client = Some(c);
                break;
            }
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }

    let Some(stream) = client else {
        warn!(pipe = %pipe_name, "timed out connecting to mpv named pipe");
        manager.mark_closed(&app_handle).await;
        return;
    };

    pump_stream(manager, app_handle, stream, cmd_rx).await;
}

#[cfg(unix)]
async fn run_ipc_loop(
    manager: std::sync::Arc<MpvManager>,
    app_handle: AppHandle,
    socket_path: String,
    cmd_rx: mpsc::UnboundedReceiver<String>,
) {
    use tokio::net::UnixStream;

    let mut client = None;
    for _ in 0..50 {
        match UnixStream::connect(&socket_path).await {
            Ok(c) => {
                client = Some(c);
                break;
            }
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }

    let Some(stream) = client else {
        warn!(socket = %socket_path, "timed out connecting to mpv unix socket");
        manager.mark_closed(&app_handle).await;
        return;
    };

    pump_stream(manager, app_handle, stream, cmd_rx).await;
}

async fn pump_stream<S>(
    manager: std::sync::Arc<MpvManager>,
    app_handle: AppHandle,
    stream: S,
    mut cmd_rx: mpsc::UnboundedReceiver<String>,
) where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (read_half, mut write_half) = tokio::io::split(stream);

    // Register observed properties right after connecting.
    let observe_cmds = [
        json!({ "command": ["observe_property", 1, "pause"] }),
        json!({ "command": ["observe_property", 2, "time-pos"] }),
        json!({ "command": ["observe_property", 3, "duration"] }),
        json!({ "command": ["observe_property", 4, "paused-for-cache"] }),
        json!({ "command": ["observe_property", 5, "speed"] }),
        json!({ "command": ["observe_property", 6, "volume"] }),
    ];
    for c in observe_cmds {
        if let Ok(line) = serde_json::to_string(&c) {
            if write_half.write_all(format!("{line}\n").as_bytes()).await.is_err() {
                manager.mark_closed(&app_handle).await;
                return;
            }
        }
    }

    let mut reader = BufReader::new(read_half).lines();
    loop {
        tokio::select! {
            maybe_cmd = cmd_rx.recv() => {
                let Some(line) = maybe_cmd else { break; };
                if write_half.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
            }
            maybe_line = reader.next_line() => {
                match maybe_line {
                    Ok(Some(line)) => {
                        if let Some(ev) = parse_mpv_ipc_line(&line) {
                            manager.handle_property_event(&app_handle, ev).await;
                        }
                    }
                    Ok(None) | Err(_) => break,
                }
            }
        }
    }

    debug!("mpv IPC loop closed");
    manager.mark_closed(&app_handle).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mpv_property_change_events() {
        assert_eq!(
            parse_mpv_ipc_line(r#"{"event":"property-change","id":1,"name":"pause","data":true}"#),
            Some(MpvPropertyEvent::Pause(true))
        );
        assert_eq!(
            parse_mpv_ipc_line(
                r#"{"event":"property-change","id":2,"name":"time-pos","data":42.75}"#
            ),
            Some(MpvPropertyEvent::TimePos(42.75))
        );
        assert_eq!(
            parse_mpv_ipc_line(
                r#"{"event":"property-change","id":4,"name":"paused-for-cache","data":false}"#
            ),
            Some(MpvPropertyEvent::Buffering(false))
        );
        assert_eq!(parse_mpv_ipc_line(r#"{"event":"end-file","reason":"eof"}"#), None);
    }
}

use std::process::Stdio;

use axum::body::Bytes;
use serde::{Deserialize, Serialize};
use tokio::{
    io::AsyncReadExt,
    process::Command,
    sync::{broadcast, RwLock},
};
use tracing::{debug, info, warn};

use crate::{
    error::AppError,
    media::hls::detect_h264_encoder,
    process::{hide_console, ProcessRegistry},
};

const SCREEN_PROC_KEY: &str = "screen-capture";
const CHUNK_SIZE: usize = 32 * 1024;
const BROADCAST_CAPACITY: usize = 128;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenStartOptions {
    #[serde(default = "default_height")]
    pub height: u32,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default = "default_bitrate_mbps")]
    pub bitrate_mbps: u32,
    #[serde(default = "default_source")]
    pub source: String,
}

fn default_height() -> u32 {
    1080
}

fn default_fps() -> u32 {
    60
}

fn default_bitrate_mbps() -> u32 {
    6
}

fn default_source() -> String {
    "desktop".to_string()
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScreenStreamStatus {
    pub active: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_mbps: u32,
    pub source: String,
    pub encoder: String,
    pub backend: String,
    pub stream_url: Option<String>,
}

struct ScreenSession {
    generation: u64,
    status: ScreenStreamStatus,
    tx: broadcast::Sender<Bytes>,
}

pub struct ScreenStreamManager {
    session: RwLock<Option<ScreenSession>>,
    next_gen: std::sync::atomic::AtomicU64,
}

impl Default for ScreenStreamManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ScreenStreamManager {
    pub fn new() -> Self {
        Self {
            session: RwLock::new(None),
            next_gen: std::sync::atomic::AtomicU64::new(1),
        }
    }

    pub async fn status(&self) -> ScreenStreamStatus {
        let guard = self.session.read().await;
        guard.as_ref().map(|s| s.status.clone()).unwrap_or_default()
    }

    pub async fn subscribe(&self) -> Result<broadcast::Receiver<Bytes>, AppError> {
        let guard = self.session.read().await;
        guard
            .as_ref()
            .map(|s| s.tx.subscribe())
            .ok_or_else(|| AppError::NotFound("screen stream not active".into()))
    }

    /// Starts zero-SSD in-RAM MPEG-TS screen capture (`ffmpeg stdout -> broadcast channel`).
    pub async fn start(
        self: &std::sync::Arc<Self>,
        ffmpeg_path: &str,
        processes: &ProcessRegistry,
        options: ScreenStartOptions,
    ) -> Result<ScreenStreamStatus, AppError> {
        self.stop(processes).await;

        let (width, height) = if options.height >= 1440 {
            (2560, 1440)
        } else if options.height <= 720 {
            (1280, 720)
        } else {
            (1920, 1080)
        };
        let fps = options.fps.clamp(15, 60);
        let bitrate_mbps = options.bitrate_mbps.clamp(2, 12);
        let source = if options.source.is_empty() {
            "desktop".to_string()
        } else {
            options.source
        };

        let encoder = detect_h264_encoder(ffmpeg_path).await;
        let (mut child, backend) = spawn_capture_ffmpeg(
            ffmpeg_path,
            encoder,
            width,
            height,
            fps,
            bitrate_mbps,
            &source,
        )
        .await?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AppError::Internal("failed to capture ffmpeg stdout pipe".into()))?;

        processes.register(SCREEN_PROC_KEY.to_string(), child).await;

        let (tx, _) = broadcast::channel::<Bytes>(BROADCAST_CAPACITY);
        let generation = self
            .next_gen
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);

        let status = ScreenStreamStatus {
            active: true,
            width,
            height,
            fps,
            bitrate_mbps,
            source,
            encoder: encoder.to_string(),
            backend: backend.to_string(),
            stream_url: Some("/api/screen/stream.ts".to_string()),
        };

        info!(
            width,
            height,
            fps,
            bitrate_mbps,
            backend = %status.backend,
            encoder = %status.encoder,
            "started zero-SSD in-RAM MPEG-TS screen capture"
        );

        {
            let mut guard = self.session.write().await;
            *guard = Some(ScreenSession {
                generation,
                status: status.clone(),
                tx: tx.clone(),
            });
        }

        // Pump MPEG-TS chunks directly from ffmpeg stdout into the in-RAM broadcast channel.
        // Clears session cleanly when ffmpeg exits so status never gets stuck active.
        let manager = std::sync::Arc::clone(self);
        tokio::spawn(async move {
            let mut reader = stdout;
            let mut buf = vec![0u8; CHUNK_SIZE];
            loop {
                match reader.read(&mut buf).await {
                    Ok(0) => break,
                    Ok(n) => {
                        let _ = tx.send(Bytes::copy_from_slice(&buf[..n]));
                    }
                    Err(err) => {
                        warn!(error = %err, "screen capture stdout read error");
                        break;
                    }
                }
            }
            debug!(generation, "screen capture stdout ended");
            let mut guard = manager.session.write().await;
            if guard.as_ref().is_some_and(|s| s.generation == generation) {
                *guard = None;
            }
        });

        Ok(status)
    }

    pub async fn stop(&self, processes: &ProcessRegistry) -> ScreenStreamStatus {
        processes.kill_by_key(SCREEN_PROC_KEY).await;
        {
            let mut guard = self.session.write().await;
            guard.take();
        }
        info!("stopped native screen capture stream");
        ScreenStreamStatus::default()
    }
}

#[allow(clippy::too_many_arguments)]
async fn spawn_capture_ffmpeg(
    ffmpeg_path: &str,
    encoder: &str,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_mbps: u32,
    source: &str,
) -> Result<(tokio::process::Child, &'static str), AppError> {
    let maxrate = format!("{}M", bitrate_mbps);
    let bufsize = format!("{}M", bitrate_mbps);
    let gop = (fps / 2).max(15).to_string();
    let window_title = source.strip_prefix("window:");

    if let Some(title) = window_title {
        if title.is_empty() {
            return Err(AppError::BadRequest("empty window title".into()));
        }
    }

    #[cfg(windows)]
    {
        let crop_region = window_title.and_then(find_window_rect);
        if let Ok(mut child) = try_spawn_ddagrab(
            ffmpeg_path,
            encoder,
            width,
            height,
            fps,
            &maxrate,
            &bufsize,
            &gop,
            crop_region,
        ) {
            // Give ddagrab a brief moment to initialize DXGI; fall back to gdigrab if it exits early.
            tokio::time::sleep(std::time::Duration::from_millis(350)).await;
            match child.try_wait() {
                Ok(None) => {
                    let backend = if window_title.is_some() {
                        "ddagrab-win"
                    } else {
                        "ddagrab"
                    };
                    return Ok((child, backend));
                }
                _ => warn!("ddagrab exited early, falling back to gdigrab"),
            }
        } else {
            warn!("ddagrab unavailable, falling back to gdigrab");
        }
    }

    let mut cmd = Command::new(ffmpeg_path);
    hide_console(&mut cmd);
    let fps_str = fps.to_string();
    let vf = format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease:flags=fast_bilinear,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,format=yuv420p"
    );

    #[cfg(windows)]
    {
        if let Some(title) = window_title {
            if let Some((x, y, w, h)) = find_window_rect(title) {
                let ox = x.to_string();
                let oy = y.to_string();
                let vs = format!("{w}x{h}");
                cmd.args([
                    "-f",
                    "gdigrab",
                    "-framerate",
                    &fps_str,
                    "-offset_x",
                    &ox,
                    "-offset_y",
                    &oy,
                    "-video_size",
                    &vs,
                    "-i",
                    "desktop",
                ]);
            } else {
                let input = format!("title={title}");
                cmd.args(["-f", "gdigrab", "-framerate", &fps_str, "-i", &input]);
            }
        } else {
            cmd.args(["-f", "gdigrab", "-framerate", &fps_str, "-i", "desktop"]);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = window_title;
        cmd.args(["-f", "x11grab", "-framerate", &fps_str, "-i", ":0.0"]);
    }

    cmd.args(["-vf", &vf]);
    append_low_latency_mpegts_args(&mut cmd, encoder, &maxrate, &bufsize, &gop);

    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| {
            AppError::Internal(format!("failed to start screen capture ffmpeg: {err}"))
        })?;

    Ok((
        child,
        if window_title.is_some() {
            "window"
        } else if cfg!(windows) {
            "gdigrab"
        } else {
            "x11grab"
        },
    ))
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn try_spawn_ddagrab(
    ffmpeg_path: &str,
    encoder: &str,
    width: u32,
    height: u32,
    fps: u32,
    maxrate: &str,
    bufsize: &str,
    gop: &str,
    crop_region: Option<(i32, i32, u32, u32)>,
) -> std::io::Result<tokio::process::Child> {
    let mut cmd = Command::new(ffmpeg_path);
    hide_console(&mut cmd);
    let crop_stage = match crop_region {
        Some((x, y, w, h)) => format!("crop={w}:{h}:{x}:{y},"),
        None => String::new(),
    };
    let filter = format!(
        "ddagrab=framerate={fps},hwdownload,format=bgra,{crop_stage}scale={width}:{height}:force_original_aspect_ratio=decrease:flags=fast_bilinear,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,format=yuv420p"
    );
    cmd.args(["-filter_complex", &filter]);
    append_low_latency_mpegts_args(&mut cmd, encoder, maxrate, bufsize, gop);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
}

/// Clamps a window rectangle `(left, top, right, bottom)` to primary screen bounds
/// and aligns origin and size to even integers (required by `yuv420p`).
#[allow(dead_code)]
fn clamp_and_align_rect(
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    screen_w: i32,
    screen_h: i32,
) -> Option<(i32, i32, u32, u32)> {
    if screen_w < 64 || screen_h < 64 {
        return None;
    }
    let x1 = left.clamp(0, screen_w);
    let y1 = top.clamp(0, screen_h);
    let x2 = right.clamp(0, screen_w);
    let y2 = bottom.clamp(0, screen_h);
    let raw_w = x2 - x1;
    let raw_h = y2 - y1;
    if raw_w < 64 || raw_h < 64 {
        return None;
    }
    let x = x1 & !1;
    let y = y1 & !1;
    let w = (raw_w & !1) as u32;
    let h = (raw_h & !1) as u32;
    Some((x, y, w.max(64), h.max(64)))
}

#[cfg(windows)]
fn find_window_rect(target_title: &str) -> Option<(i32, i32, u32, u32)> {
    use windows_sys::Win32::{
        Foundation::{BOOL, HWND, LPARAM, RECT},
        UI::WindowsAndMessaging::{
            EnumWindows, GetSystemMetrics, GetWindowRect, GetWindowTextW, IsIconic,
            IsWindowVisible, SM_CXSCREEN, SM_CYSCREEN,
        },
    };

    struct SearchState<'a> {
        needle: &'a str,
        exact_rect: Option<RECT>,
        partial_rect: Option<RECT>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state = &mut *(lparam as *mut SearchState<'_>);
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        let mut buf = [0u16; 512];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..len as usize]);
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return 1;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return 1;
        }
        if trimmed.eq_ignore_ascii_case(state.needle) {
            state.exact_rect = Some(rect);
            return 0; // stop early on exact match
        }
        if state.partial_rect.is_none()
            && trimmed
                .to_ascii_lowercase()
                .contains(&state.needle.to_ascii_lowercase())
        {
            state.partial_rect = Some(rect);
        }
        1
    }

    let mut state = SearchState {
        needle: target_title.trim(),
        exact_rect: None,
        partial_rect: None,
    };
    unsafe {
        EnumWindows(Some(enum_proc), &mut state as *mut SearchState<'_> as LPARAM);
    }
    let rect = state.exact_rect.or(state.partial_rect)?;
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    clamp_and_align_rect(rect.left, rect.top, rect.right, rect.bottom, screen_w, screen_h)
}

fn append_low_latency_mpegts_args(
    cmd: &mut Command,
    encoder: &str,
    maxrate: &str,
    bufsize: &str,
    gop: &str,
) {
    match encoder {
        "h264_nvenc" => {
            cmd.args([
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p1",
                "-tune",
                "ull",
                "-zerolatency",
                "1",
                "-b:v",
                maxrate,
                "-maxrate",
                maxrate,
                "-bufsize",
                bufsize,
            ]);
        }
        "h264_qsv" => {
            cmd.args([
                "-c:v", "h264_qsv", "-preset", "veryfast", "-b:v", maxrate, "-maxrate", maxrate,
                "-bufsize", bufsize,
            ]);
        }
        "h264_amf" => {
            cmd.args([
                "-c:v",
                "h264_amf",
                "-usage",
                "ultralowlatency",
                "-b:v",
                maxrate,
                "-maxrate",
                maxrate,
                "-bufsize",
                bufsize,
            ]);
        }
        _ => {
            cmd.args([
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-tune",
                "zerolatency",
                "-b:v",
                maxrate,
                "-maxrate",
                maxrate,
                "-bufsize",
                bufsize,
            ]);
        }
    }

    cmd.args([
        "-g",
        gop,
        "-keyint_min",
        gop,
        "-sc_threshold",
        "0",
        "-an",
        "-flush_packets",
        "1",
        "-f",
        "mpegts",
        "-mpegts_flags",
        "+resend_headers",
        "pipe:1",
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn screen_manager_defaults_inactive_and_subscribe_fails_when_stopped() {
        let mgr = ScreenStreamManager::new();
        assert!(!mgr.status().await.active);
        assert!(mgr.subscribe().await.is_err());
    }

    #[test]
    fn clamps_and_aligns_window_rect_to_even_bounds() {
        assert_eq!(
            clamp_and_align_rect(-15, 21, 1935, 1085, 1920, 1080),
            Some((0, 20, 1920, 1058))
        );
        assert_eq!(clamp_and_align_rect(100, 100, 120, 120, 1920, 1080), None);
        assert_eq!(clamp_and_align_rect(0, 0, 500, 500, 0, 0), None);
    }
}

use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    path::PathBuf,
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::Duration,
};

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use libloading::{Library, Symbol};
use smallvec::smallvec;

use crate::core::mpv_ipc::{MpvSnapshot, MpvTrack, TrackKind};

// libmpv C API constants (from mpv/client.h and mpv/render.h).
const MPV_FORMAT_STRING: c_int = 1;
const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_INT64: c_int = 4;
const MPV_FORMAT_DOUBLE: c_int = 5;
const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_SW_SIZE: c_int = 17;
const MPV_RENDER_PARAM_SW_FORMAT: c_int = 18;
const MPV_RENDER_PARAM_SW_STRIDE: c_int = 19;
const MPV_RENDER_PARAM_SW_POINTER: c_int = 20;
const MPV_RENDER_PARAM_INVALID: c_int = 0;
const MPV_RENDER_UPDATE_FRAME: u64 = 1;

#[repr(C)]
struct MpvRenderParam {
    kind: c_int,
    data: *mut c_void,
}

type MpvHandle = c_void;
type MpvRenderContext = c_void;
type UpdateCallback = unsafe extern "C" fn(ctx: *mut c_void);

type FnCreate = unsafe extern "C" fn() -> *mut MpvHandle;
type FnSetOptionString =
    unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int;
type FnInitialize = unsafe extern "C" fn(*mut MpvHandle) -> c_int;
type FnTerminateDestroy = unsafe extern "C" fn(*mut MpvHandle);
type FnCommand = unsafe extern "C" fn(*mut MpvHandle, *mut *const c_char) -> c_int;
type FnSetPropertyString =
    unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int;
type FnGetProperty =
    unsafe extern "C" fn(*mut MpvHandle, *const c_char, c_int, *mut c_void) -> c_int;
type FnGetPropertyString = unsafe extern "C" fn(*mut MpvHandle, *const c_char) -> *mut c_char;
type FnFree = unsafe extern "C" fn(*mut c_void);
type FnRenderContextCreate =
    unsafe extern "C" fn(*mut *mut MpvRenderContext, *mut MpvHandle, *mut MpvRenderParam) -> c_int;
type FnRenderContextSetUpdateCallback =
    unsafe extern "C" fn(*mut MpvRenderContext, Option<UpdateCallback>, *mut c_void);
type FnRenderContextUpdate = unsafe extern "C" fn(*mut MpvRenderContext) -> u64;
type FnRenderContextRender =
    unsafe extern "C" fn(*mut MpvRenderContext, *mut MpvRenderParam) -> c_int;
type FnRenderContextFree = unsafe extern "C" fn(*mut MpvRenderContext);

unsafe extern "C" fn on_mpv_render_update(ctx: *mut c_void) {
    if !ctx.is_null() {
        let flag = &*(ctx as *const AtomicBool);
        flag.store(true, Ordering::Release);
    }
}

pub enum LibMpvCmd {
    Open {
        url: String,
        start_time: f64,
        paused: bool,
        volume: f64,
        hwdec_enabled: bool,
    },
    SetPause(bool),
    Seek(f64),
    SetSpeed(f64),
    SetVolume(f64),
    SetAudioTrack(Option<i64>),
    SetSubTrack(Option<i64>),
    AddSubtitle(String),
    SetSubDelay(f64),
    SetSubScale(f64),
    SetCacheMb(u32),
    Stop,
    Shutdown,
}

pub enum LibMpvEvent {
    Snapshot(MpvSnapshot),
    Error(String),
    Stopped,
}

pub struct LibMpvPlayer {
    cmd_tx: Option<mpsc::Sender<LibMpvCmd>>,
    ev_rx: Option<mpsc::Receiver<LibMpvEvent>>,
    /// Single-slot mailbox prevents frame backlog from starving UI scroll/input events.
    pending_frame: Arc<Mutex<Option<Arc<RenderImage>>>>,
    target_w: Arc<AtomicU32>,
    target_h: Arc<AtomicU32>,
    active: Arc<AtomicBool>,
    pub dll_path: Option<String>,
    pub snapshot: MpvSnapshot,
    pub latest_frame: Option<Arc<RenderImage>>,
}

impl Default for LibMpvPlayer {
    fn default() -> Self {
        Self::new(None)
    }
}

impl LibMpvPlayer {
    pub fn new(override_path: Option<&str>) -> Self {
        let dll_path = resolve_libmpv_dll(override_path);
        Self {
            cmd_tx: None,
            ev_rx: None,
            pending_frame: Arc::new(Mutex::new(None)),
            target_w: Arc::new(AtomicU32::new(1280)),
            target_h: Arc::new(AtomicU32::new(720)),
            active: Arc::new(AtomicBool::new(false)),
            dll_path,
            snapshot: MpvSnapshot::default(),
            latest_frame: None,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub fn set_render_size(&self, w: u32, h: u32) {
        // Keep SW frame blit fast (~1280x720 max) while GPUI's D3D11 sampler scales smoothly.
        let safe_w = w.max(320) as f32;
        let safe_h = h.max(180) as f32;
        let scale = (1280.0 / safe_w).min(720.0 / safe_h).min(1.0);
        let cw = ((safe_w * scale) as u32).max(320) & !1;
        let ch = ((safe_h * scale) as u32).max(180) & !1;
        self.target_w.store(cw, Ordering::Relaxed);
        self.target_h.store(ch, Ordering::Relaxed);
    }

    fn ensure_worker(&mut self) -> Result<(), String> {
        if self.cmd_tx.is_some() {
            return Ok(());
        }
        let Some(dll_path) = self.dll_path.clone() else {
            return Err("libmpv-2.dll not found next to cinecast-desktop.exe".to_string());
        };

        let (cmd_tx, cmd_rx) = mpsc::channel::<LibMpvCmd>();
        let (ev_tx, ev_rx) = mpsc::channel::<LibMpvEvent>();
        let pending_frame = Arc::clone(&self.pending_frame);
        let target_w = Arc::clone(&self.target_w);
        let target_h = Arc::clone(&self.target_h);
        let active = Arc::clone(&self.active);

        thread::spawn(move || {
            run_libmpv_worker(
                &dll_path,
                cmd_rx,
                ev_tx,
                pending_frame,
                target_w,
                target_h,
                active,
            );
        });

        self.cmd_tx = Some(cmd_tx);
        self.ev_rx = Some(ev_rx);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open(
        &mut self,
        url: &str,
        start_time: f64,
        paused: bool,
        volume: f64,
        hwdec_enabled: bool,
    ) -> Result<(), String> {
        self.ensure_worker()?;
        self.active.store(true, Ordering::Relaxed);
        self.snapshot = MpvSnapshot::default();
        self.send(LibMpvCmd::Open {
            url: url.to_string(),
            start_time,
            paused,
            volume,
            hwdec_enabled,
        });
        Ok(())
    }

    /// Drains the latest rendered frame & telemetry snapshots.
    /// Returns `(superseded_frames, error, state_changed)`.
    pub fn poll_events(&mut self) -> (Vec<Arc<RenderImage>>, Option<String>, bool) {
        let mut old_frames = Vec::new();
        let mut error = None;
        let mut changed = false;

        if let Ok(mut slot) = self.pending_frame.try_lock() {
            if let Some(img) = slot.take() {
                changed = true;
                if let Some(prev) = self.latest_frame.replace(img) {
                    old_frames.push(prev);
                }
            }
        }

        if let Some(rx) = &self.ev_rx {
            while let Ok(ev) = rx.try_recv() {
                changed = true;
                match ev {
                    LibMpvEvent::Snapshot(snap) => {
                        self.snapshot = snap;
                    }
                    LibMpvEvent::Error(msg) => {
                        error = Some(msg);
                    }
                    LibMpvEvent::Stopped => {
                        self.active.store(false, Ordering::Relaxed);
                        if let Some(prev) = self.latest_frame.take() {
                            old_frames.push(prev);
                        }
                    }
                }
            }
        }
        (old_frames, error, changed)
    }

    pub fn set_pause(&self, paused: bool) {
        self.send(LibMpvCmd::SetPause(paused));
    }

    pub fn seek_absolute(&self, time: f64) {
        self.send(LibMpvCmd::Seek(time.max(0.0)));
    }

    pub fn set_speed(&self, speed: f64) {
        self.send(LibMpvCmd::SetSpeed(speed.clamp(0.5, 2.0)));
    }

    pub fn set_volume(&self, volume: f64) {
        self.send(LibMpvCmd::SetVolume(volume.clamp(0.0, 100.0)));
    }

    pub fn set_audio_track(&self, id: Option<i64>) {
        self.send(LibMpvCmd::SetAudioTrack(id));
    }

    pub fn set_subtitle_track(&self, id: Option<i64>) {
        self.send(LibMpvCmd::SetSubTrack(id));
    }

    pub fn add_external_subtitle(&self, path: &str) {
        self.send(LibMpvCmd::AddSubtitle(path.to_string()));
    }

    pub fn set_sub_delay(&self, delay: f64) {
        self.send(LibMpvCmd::SetSubDelay(delay));
    }

    pub fn set_sub_scale(&self, scale: f64) {
        self.send(LibMpvCmd::SetSubScale(scale.clamp(0.5, 2.0)));
    }

    pub fn set_cache_mb(&self, mb: u32) {
        self.send(LibMpvCmd::SetCacheMb(mb.clamp(32, 256)));
    }

    pub fn stop(&mut self) {
        self.active.store(false, Ordering::Relaxed);
        self.send(LibMpvCmd::Stop);
        self.snapshot = MpvSnapshot::default();
        self.latest_frame = None;
    }

    pub fn shutdown(&mut self) {
        self.active.store(false, Ordering::Relaxed);
        if let Some(tx) = self.cmd_tx.take() {
            let _ = tx.send(LibMpvCmd::Shutdown);
        }
        self.ev_rx = None;
        self.latest_frame = None;
    }

    fn send(&self, cmd: LibMpvCmd) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(cmd);
        }
    }
}

impl Drop for LibMpvPlayer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_libmpv_worker(
    dll_path: &str,
    cmd_rx: mpsc::Receiver<LibMpvCmd>,
    ev_tx: mpsc::Sender<LibMpvEvent>,
    pending_frame: Arc<Mutex<Option<Arc<RenderImage>>>>,
    target_w: Arc<AtomicU32>,
    target_h: Arc<AtomicU32>,
    active: Arc<AtomicBool>,
) {
    let lib = match unsafe { Library::new(dll_path) } {
        Ok(l) => l,
        Err(e) => {
            let _ = ev_tx.send(LibMpvEvent::Error(format!("load libmpv failed: {e}")));
            active.store(false, Ordering::Relaxed);
            return;
        }
    };

    unsafe {
        let Ok(mpv_create): Result<Symbol<FnCreate>, _> = lib.get(b"mpv_create") else {
            let _ = ev_tx.send(LibMpvEvent::Error("missing mpv_create symbol".into()));
            return;
        };
        let Ok(mpv_set_option_string): Result<Symbol<FnSetOptionString>, _> =
            lib.get(b"mpv_set_option_string")
        else {
            return;
        };
        let Ok(mpv_initialize): Result<Symbol<FnInitialize>, _> = lib.get(b"mpv_initialize") else {
            return;
        };
        let Ok(mpv_terminate_destroy): Result<Symbol<FnTerminateDestroy>, _> =
            lib.get(b"mpv_terminate_destroy")
        else {
            return;
        };
        let Ok(mpv_command): Result<Symbol<FnCommand>, _> = lib.get(b"mpv_command") else {
            return;
        };
        let Ok(mpv_set_property_string): Result<Symbol<FnSetPropertyString>, _> =
            lib.get(b"mpv_set_property_string")
        else {
            return;
        };
        let Ok(mpv_get_property): Result<Symbol<FnGetProperty>, _> = lib.get(b"mpv_get_property")
        else {
            return;
        };
        let Ok(mpv_get_property_string): Result<Symbol<FnGetPropertyString>, _> =
            lib.get(b"mpv_get_property_string")
        else {
            return;
        };
        let Ok(mpv_free): Result<Symbol<FnFree>, _> = lib.get(b"mpv_free") else {
            return;
        };
        let Ok(mpv_render_context_create): Result<Symbol<FnRenderContextCreate>, _> =
            lib.get(b"mpv_render_context_create")
        else {
            return;
        };
        let Ok(mpv_render_context_set_update_callback): Result<
            Symbol<FnRenderContextSetUpdateCallback>,
            _,
        > = lib.get(b"mpv_render_context_set_update_callback") else {
            return;
        };
        let Ok(mpv_render_context_update): Result<Symbol<FnRenderContextUpdate>, _> =
            lib.get(b"mpv_render_context_update")
        else {
            return;
        };
        let Ok(mpv_render_context_render): Result<Symbol<FnRenderContextRender>, _> =
            lib.get(b"mpv_render_context_render")
        else {
            return;
        };
        let Ok(mpv_render_context_free): Result<Symbol<FnRenderContextFree>, _> =
            lib.get(b"mpv_render_context_free")
        else {
            return;
        };

        let ctx = mpv_create();
        if ctx.is_null() {
            let _ = ev_tx.send(LibMpvEvent::Error("mpv_create returned null".into()));
            return;
        }

        // Configure pure libmpv rendering (no child window, full codec + ASS subtitle support).
        // force-seekable + demuxer-seekable-cache ensure reliable seeking over Cloudflare tunnels.
        for (k, v) in [
            ("vo", "libmpv"),
            ("hwdec", "auto-copy"),
            ("keep-open", "yes"),
            ("force-seekable", "yes"),
            ("demuxer-seekable-cache", "yes"),
            ("demuxer-max-bytes", "64MiB"),
            ("demuxer-max-back-bytes", "16MiB"),
            ("demuxer-readahead-secs", "20"),
            ("audio-display", "no"),
            ("video-timing-offset", "0"),
        ] {
            let ck = CString::new(k).expect("key");
            let cv = CString::new(v).expect("val");
            mpv_set_option_string(ctx, ck.as_ptr(), cv.as_ptr());
        }

        if mpv_initialize(ctx) < 0 {
            mpv_terminate_destroy(ctx);
            let _ = ev_tx.send(LibMpvEvent::Error("mpv_initialize failed".into()));
            return;
        }

        // Create software render context outputting native BGRA pixels directly for GPUI RenderImage.
        let sw_api = CString::new("sw").expect("sw");
        let mut params = [
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_API_TYPE,
                data: sw_api.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        let mut render_ctx: *mut MpvRenderContext = ptr::null_mut();
        if mpv_render_context_create(&mut render_ctx, ctx, params.as_mut_ptr()) < 0
            || render_ctx.is_null()
        {
            mpv_terminate_destroy(ctx);
            let _ = ev_tx.send(LibMpvEvent::Error(
                "mpv_render_context_create(sw) failed".into(),
            ));
            return;
        }

        let frame_dirty = Box::new(AtomicBool::new(false));
        let frame_dirty_ptr = &*frame_dirty as *const AtomicBool as *mut c_void;
        mpv_render_context_set_update_callback(
            render_ctx,
            Some(on_mpv_render_update),
            frame_dirty_ptr,
        );

        let sw_format = CString::new("bgr0").expect("bgr0");
        let mut last_snap_at = std::time::Instant::now();
        let mut last_seek_at: Option<std::time::Instant> = None;
        let mut last_pause: Option<bool> = None;
        let mut last_speed: Option<f64> = None;
        let mut last_volume: Option<f64> = None;

        'main: loop {
            // Drain commands first so play/pause/seek feel instant.
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    LibMpvCmd::Open {
                        url,
                        start_time,
                        paused,
                        volume,
                        hwdec_enabled,
                    } => {
                        set_prop(
                            &mpv_set_property_string,
                            ctx,
                            "hwdec",
                            if hwdec_enabled { "auto-copy" } else { "no" },
                        );
                        set_prop(
                            &mpv_set_property_string,
                            ctx,
                            "pause",
                            if paused { "yes" } else { "no" },
                        );
                        set_prop(
                            &mpv_set_property_string,
                            ctx,
                            "volume",
                            &format!("{:.0}", volume.clamp(0.0, 100.0)),
                        );
                        last_pause = Some(paused);
                        last_speed = Some(1.0);
                        last_volume = Some(volume.clamp(0.0, 100.0));
                        let is_live_stream = url.contains("/api/screen/stream.ts");
                        if is_live_stream {
                            set_prop(&mpv_set_property_string, ctx, "cache", "no");
                            set_prop(&mpv_set_property_string, ctx, "demuxer-readahead-secs", "0.3");
                            set_prop(&mpv_set_property_string, ctx, "video-sync", "desync");
                        } else {
                            set_prop(&mpv_set_property_string, ctx, "cache", "yes");
                            set_prop(&mpv_set_property_string, ctx, "demuxer-readahead-secs", "20");
                            set_prop(&mpv_set_property_string, ctx, "video-sync", "audio");
                        }
                        let c_load = CString::new("loadfile").expect("loadfile");
                        let c_url =
                            CString::new(url).unwrap_or_else(|_| CString::new("").expect("empty"));
                        let c_mode = CString::new("replace").expect("replace");
                        if start_time > 0.5 && !is_live_stream {
                            let c_empty = CString::new("-1").expect("idx");
                            let c_opts =
                                CString::new(format!("start={start_time:.2}")).expect("opts");
                            let mut argv = [
                                c_load.as_ptr(),
                                c_url.as_ptr(),
                                c_mode.as_ptr(),
                                c_empty.as_ptr(),
                                c_opts.as_ptr(),
                                ptr::null(),
                            ];
                            mpv_command(ctx, argv.as_mut_ptr());
                        } else {
                            let mut argv = [
                                c_load.as_ptr(),
                                c_url.as_ptr(),
                                c_mode.as_ptr(),
                                ptr::null(),
                            ];
                            mpv_command(ctx, argv.as_mut_ptr());
                        }
                        active.store(true, Ordering::Relaxed);
                        last_seek_at = None;
                    }
                    LibMpvCmd::SetPause(p) => {
                        if last_pause != Some(p) {
                            last_pause = Some(p);
                            set_prop(
                                &mpv_set_property_string,
                                ctx,
                                "pause",
                                if p { "yes" } else { "no" },
                            );
                        }
                    }
                    LibMpvCmd::Seek(t) => {
                        // Throttle retries with a 1.0s cooldown instead of permanently blocking the
                        // same timestamp — fixes seeks ignored before remote HTTP headers finish loading.
                        let ready = last_seek_at
                            .map(|prev| prev.elapsed() >= Duration::from_millis(1000))
                            .unwrap_or(true);
                        if ready {
                            last_seek_at = Some(std::time::Instant::now());
                            let c_seek = CString::new("seek").expect("seek");
                            let c_time = CString::new(format!("{t:.3}")).expect("t");
                            let c_abs = CString::new("absolute").expect("abs");
                            let mut argv = [
                                c_seek.as_ptr(),
                                c_time.as_ptr(),
                                c_abs.as_ptr(),
                                ptr::null(),
                            ];
                            mpv_command(ctx, argv.as_mut_ptr());
                        }
                    }
                    LibMpvCmd::SetSpeed(s) => {
                        let changed = last_speed.is_none_or(|prev| (prev - s).abs() > 0.001);
                        if changed {
                            last_speed = Some(s);
                            set_prop(&mpv_set_property_string, ctx, "speed", &format!("{s:.3}"));
                        }
                    }
                    LibMpvCmd::SetVolume(v) => {
                        let clamped = v.clamp(0.0, 100.0);
                        let changed =
                            last_volume.is_none_or(|prev| (prev - clamped).abs() > 0.25);
                        if changed {
                            last_volume = Some(clamped);
                            set_prop(
                                &mpv_set_property_string,
                                ctx,
                                "volume",
                                &format!("{clamped:.1}"),
                            );
                        }
                    }
                    LibMpvCmd::SetAudioTrack(id) => match id {
                        Some(tid) => {
                            set_prop(&mpv_set_property_string, ctx, "aid", &tid.to_string())
                        }
                        None => set_prop(&mpv_set_property_string, ctx, "aid", "no"),
                    },
                    LibMpvCmd::SetSubTrack(id) => match id {
                        Some(tid) => {
                            set_prop(&mpv_set_property_string, ctx, "sid", &tid.to_string())
                        }
                        None => set_prop(&mpv_set_property_string, ctx, "sid", "no"),
                    },
                    LibMpvCmd::AddSubtitle(path) => {
                        let c_cmd = CString::new("sub-add").expect("sub-add");
                        let c_path =
                            CString::new(path).unwrap_or_else(|_| CString::new("").expect("empty"));
                        let c_sel = CString::new("select").expect("select");
                        let mut argv =
                            [c_cmd.as_ptr(), c_path.as_ptr(), c_sel.as_ptr(), ptr::null()];
                        mpv_command(ctx, argv.as_mut_ptr());
                    }
                    LibMpvCmd::SetSubDelay(d) => {
                        set_prop(
                            &mpv_set_property_string,
                            ctx,
                            "sub-delay",
                            &format!("{d:.2}"),
                        );
                    }
                    LibMpvCmd::SetSubScale(s) => {
                        set_prop(
                            &mpv_set_property_string,
                            ctx,
                            "sub-scale",
                            &format!("{s:.2}"),
                        );
                    }
                    LibMpvCmd::SetCacheMb(mb) => {
                        let clamped = mb.clamp(32, 256);
                        let back = (clamped / 4).max(8);
                        set_prop(
                            &mpv_set_property_string,
                            ctx,
                            "demuxer-max-bytes",
                            &format!("{clamped}MiB"),
                        );
                        set_prop(
                            &mpv_set_property_string,
                            ctx,
                            "demuxer-max-back-bytes",
                            &format!("{back}MiB"),
                        );
                    }
                    LibMpvCmd::Stop => {
                        let c_stop = CString::new("stop").expect("stop");
                        let mut argv = [c_stop.as_ptr(), ptr::null()];
                        mpv_command(ctx, argv.as_mut_ptr());
                        active.store(false, Ordering::Relaxed);
                        let _ = ev_tx.send(LibMpvEvent::Stopped);
                    }
                    LibMpvCmd::Shutdown => {
                        break 'main;
                    }
                }
            }

            // Render a fresh BGRA frame directly into GPUI whenever libmpv signals update.
            let should_render = frame_dirty.swap(false, Ordering::AcqRel)
                || (mpv_render_context_update(render_ctx) & MPV_RENDER_UPDATE_FRAME) != 0;

            // Backpressure: skip rendering if the UI thread hasn't consumed the previous frame yet
            // (e.g. while minimized or throttled) to prevent wasted CPU and memory churn.
            let slot_busy = pending_frame
                .lock()
                .map(|s| s.is_some())
                .unwrap_or(false);
            if should_render && !slot_busy && active.load(Ordering::Relaxed) {
                let w = target_w.load(Ordering::Relaxed) as c_int;
                let h = target_h.load(Ordering::Relaxed) as c_int;
                let stride = (w as usize) * 4;
                let mut buf = vec![0u8; stride * (h as usize)];
                let mut size = [w, h];
                let mut stride_c = stride;
                let mut render_params = [
                    MpvRenderParam {
                        kind: MPV_RENDER_PARAM_SW_SIZE,
                        data: size.as_mut_ptr() as *mut c_void,
                    },
                    MpvRenderParam {
                        kind: MPV_RENDER_PARAM_SW_FORMAT,
                        data: sw_format.as_ptr() as *mut c_void,
                    },
                    MpvRenderParam {
                        kind: MPV_RENDER_PARAM_SW_STRIDE,
                        data: (&mut stride_c as *mut usize) as *mut c_void,
                    },
                    MpvRenderParam {
                        kind: MPV_RENDER_PARAM_SW_POINTER,
                        data: buf.as_mut_ptr() as *mut c_void,
                    },
                    MpvRenderParam {
                        kind: MPV_RENDER_PARAM_INVALID,
                        data: ptr::null_mut(),
                    },
                ];
                if mpv_render_context_render(render_ctx, render_params.as_mut_ptr()) >= 0 {
                    // Ensure alpha channel is fully opaque (bgr0 leaves byte 3 undefined).
                    for px in buf.as_chunks_mut::<4>().0 {
                        px[3] = 255;
                    }
                    if let Some(rgba) = RgbaImage::from_raw(w as u32, h as u32, buf) {
                        let image = Arc::new(RenderImage::new(smallvec![Frame::new(rgba)]));
                        if let Ok(mut slot) = pending_frame.lock() {
                            *slot = Some(image);
                        }
                    }
                }
            }

            // Refresh telemetry snapshot every 250ms.
            if active.load(Ordering::Relaxed)
                && last_snap_at.elapsed() >= Duration::from_millis(250)
            {
                last_snap_at = std::time::Instant::now();
                let snap =
                    read_snapshot(ctx, &mpv_get_property, &mpv_get_property_string, &mpv_free);
                let _ = ev_tx.send(LibMpvEvent::Snapshot(snap));
            }

            thread::sleep(Duration::from_millis(8));
        }

        mpv_render_context_set_update_callback(render_ctx, None, ptr::null_mut());
        mpv_render_context_free(render_ctx);
        mpv_terminate_destroy(ctx);
        drop(frame_dirty);
    }
}

unsafe fn set_prop(func: &Symbol<FnSetPropertyString>, ctx: *mut MpvHandle, key: &str, val: &str) {
    if let (Ok(ck), Ok(cv)) = (CString::new(key), CString::new(val)) {
        func(ctx, ck.as_ptr(), cv.as_ptr());
    }
}

unsafe fn get_double(func: &Symbol<FnGetProperty>, ctx: *mut MpvHandle, key: &str) -> f64 {
    let mut out: f64 = 0.0;
    if let Ok(ck) = CString::new(key) {
        if func(
            ctx,
            ck.as_ptr(),
            MPV_FORMAT_DOUBLE,
            (&mut out as *mut f64) as *mut c_void,
        ) >= 0
        {
            return out.max(0.0);
        }
    }
    0.0
}

unsafe fn get_int(func: &Symbol<FnGetProperty>, ctx: *mut MpvHandle, key: &str) -> i64 {
    let mut out: i64 = 0;
    if let Ok(ck) = CString::new(key) {
        if func(
            ctx,
            ck.as_ptr(),
            MPV_FORMAT_INT64,
            (&mut out as *mut i64) as *mut c_void,
        ) >= 0
        {
            return out;
        }
    }
    0
}

unsafe fn get_flag(func: &Symbol<FnGetProperty>, ctx: *mut MpvHandle, key: &str) -> bool {
    let mut out: c_int = 0;
    if let Ok(ck) = CString::new(key) {
        if func(
            ctx,
            ck.as_ptr(),
            MPV_FORMAT_FLAG,
            (&mut out as *mut c_int) as *mut c_void,
        ) >= 0
        {
            return out != 0;
        }
    }
    false
}

unsafe fn get_string(
    func: &Symbol<FnGetProperty>,
    free: &Symbol<FnFree>,
    ctx: *mut MpvHandle,
    key: &str,
) -> Option<String> {
    let ck = CString::new(key).ok()?;
    let mut ptr: *mut c_char = ptr::null_mut();
    if func(
        ctx,
        ck.as_ptr(),
        MPV_FORMAT_STRING,
        (&mut ptr as *mut *mut c_char) as *mut c_void,
    ) >= 0
        && !ptr.is_null()
    {
        let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
        free(ptr as *mut c_void);
        Some(s)
    } else {
        None
    }
}

unsafe fn read_snapshot(
    ctx: *mut MpvHandle,
    get_prop: &Symbol<FnGetProperty>,
    get_str: &Symbol<FnGetPropertyString>,
    free: &Symbol<FnFree>,
) -> MpvSnapshot {
    let hw =
        get_string(get_prop, free, ctx, "hwdec-current").filter(|s| !s.is_empty() && s != "no");
    let tracks = CString::new("track-list")
        .ok()
        .map(|k| get_str(ctx, k.as_ptr()))
        .filter(|p| !p.is_null())
        .map(|p| {
            let json_str = CStr::from_ptr(p).to_string_lossy().into_owned();
            free(p as *mut c_void);
            serde_json::from_str::<serde_json::Value>(&json_str)
                .ok()
                .map(|v| parse_tracks(&v))
                .unwrap_or_default()
        })
        .unwrap_or_default();

    MpvSnapshot {
        time_pos: get_double(get_prop, ctx, "time-pos"),
        duration: get_double(get_prop, ctx, "duration"),
        paused: get_flag(get_prop, ctx, "pause"),
        cache_duration: get_double(get_prop, ctx, "demuxer-cache-duration"),
        hwdec: hw,
        width: get_int(get_prop, ctx, "video-params/w").max(0) as u32,
        height: get_int(get_prop, ctx, "video-params/h").max(0) as u32,
        fps: get_double(get_prop, ctx, "estimated-vf-fps"),
        tracks,
    }
}

fn parse_tracks(data: &serde_json::Value) -> Vec<MpvTrack> {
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
            Some(MpvTrack {
                id,
                kind,
                title: item
                    .get("title")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                lang: item
                    .get("lang")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                codec: item
                    .get("codec")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                selected: item
                    .get("selected")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            })
        })
        .collect()
}

pub fn resolve_libmpv_dll(override_path: Option<&str>) -> Option<String> {
    if let Some(p_str) = override_path {
        let p = PathBuf::from(p_str);
        if p.is_file() && p_str.to_lowercase().ends_with(".dll") {
            return Some(p_str.to_string());
        }
    }

    if let Ok(env_path) = std::env::var("CINECAST_LIBMPV") {
        let p = PathBuf::from(&env_path);
        if p.is_file() {
            return Some(env_path);
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let beside = dir.join("libmpv-2.dll");
            if beside.is_file() {
                return Some(beside.to_string_lossy().into_owned());
            }
        }
    }

    for candidate in [
        r"C:\Program Files\MPV Player\libmpv-2.dll",
        r"C:\Program Files\mpv\libmpv-2.dll",
    ] {
        if PathBuf::from(candidate).is_file() {
            return Some(candidate.to_string());
        }
    }
    None
}

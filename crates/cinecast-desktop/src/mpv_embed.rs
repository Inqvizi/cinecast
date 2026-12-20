use std::{
    io::Write,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::Duration,
};

use serde_json::json;
use uuid::Uuid;

pub struct MpvEmbed {
    child: Option<Child>,
    cmd_tx: Option<mpsc::Sender<String>>,
    running: Arc<AtomicBool>,
    child_hwnd: Option<isize>,
}

impl Default for MpvEmbed {
    fn default() -> Self {
        Self::new()
    }
}

impl MpvEmbed {
    pub fn new() -> Self {
        Self {
            child: None,
            cmd_tx: None,
            running: Arc::new(AtomicBool::new(false)),
            child_hwnd: None,
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn open_embedded(
        &mut self,
        mpv_path: &str,
        parent_hwnd: isize,
        stream_url: &str,
        start_time: f64,
        paused: bool,
        volume: f64,
    ) -> Result<(), String> {
        self.stop();

        let pipe_name = format!(r"\\.\pipe\cinecast-exp-mpv-{}", Uuid::new_v4().simple());
        let mut cmd = Command::new(mpv_path);
        cmd.args([
            &format!("--wid={parent_hwnd}"),
            "--no-border",
            "--force-window=yes",
            "--keep-open=yes",
            "--hwdec=auto-safe",
            "--demuxer-max-bytes=150MiB",
            "--demuxer-readahead-secs=30",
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
        let running = Arc::new(AtomicBool::new(true));
        let running_clone = Arc::clone(&running);

        thread::spawn(move || {
            for _ in 0..50 {
                if let Ok(mut pipe) = std::fs::OpenOptions::new().write(true).open(&pipe_name) {
                    while let Ok(line) = cmd_rx.recv() {
                        if pipe.write_all(line.as_bytes()).is_err() {
                            break;
                        }
                    }
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            running_clone.store(false, Ordering::Relaxed);
        });

        self.child = Some(child);
        self.cmd_tx = Some(cmd_tx);
        self.running = running;
        self.child_hwnd = Some(parent_hwnd);
        Ok(())
    }

    pub fn sync(&self, paused: bool, target_time: f64) {
        self.send_json(json!(["set_property", "pause", paused]));
        if target_time > 0.0 {
            self.send_json(json!(["seek", target_time, "absolute"]));
        }
    }

    pub fn set_volume(&self, volume: f64) {
        self.send_json(json!(["set_property", "volume", volume.clamp(0.0, 100.0)]));
    }

    pub fn update_bounds(&self, _x: i32, _y: i32, _w: i32, _h: i32) {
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
                        _x,
                        _y,
                        _w.max(1),
                        _h.max(1),
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }

    pub fn stop(&mut self) {
        self.send_json(json!(["quit"]));
        self.cmd_tx = None;
        self.running.store(false, Ordering::Relaxed);
        self.child_hwnd = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn send_json(&self, command: serde_json::Value) {
        if let Some(tx) = &self.cmd_tx {
            if let Ok(line) = serde_json::to_string(&json!({ "command": command })) {
                let _ = tx.send(format!("{line}\n"));
            }
        }
    }
}

impl Drop for MpvEmbed {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn resolve_mpv_binary() -> Option<String> {
    if let Ok(override_path) = std::env::var("CINECAST_MPV") {
        let p = PathBuf::from(&override_path);
        if p.is_file() {
            return Some(override_path);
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

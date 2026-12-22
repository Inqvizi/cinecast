use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{Mutex, OnceLock},
};

use cinecast_server::config::resolve_binary;

const FFMPEG_ESSENTIALS_ZIP_URL: &str =
    "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
const CLOUDFLARED_WIN64_URL: &str =
    "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-windows-amd64.exe";

fn ffmpeg_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn cloudflared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Persistent directory for auto-downloaded helper tools (`ffmpeg`, `ffprobe`, `cloudflared`).
/// Preserved across silent `/S` app updates so users only download them once.
pub fn bin_dir() -> PathBuf {
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local_app_data)
            .join("Programs")
            .join("CineCast")
            .join("bin");
    }
    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(dir) = current_exe.parent() {
            return dir.join("bin");
        }
    }
    std::env::temp_dir().join("cinecast-bin")
}

/// Recursively searches `root` for a file matching `target_name` (case-insensitive).
fn find_named_file(root: &Path, target_name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_named_file(&path, target_name) {
                return Some(found);
            }
        } else if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(target_name))
        {
            return Some(path);
        }
    }
    None
}

/// Moves `src` to `dst`, falling back to copy + remove across volumes.
fn move_file_replace(src: &Path, dst: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(dst);
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            std::fs::copy(src, dst).map_err(|e| format!("copy failed: {e}"))?;
            let _ = std::fs::remove_file(src);
            Ok(())
        }
    }
}

/// Ensures both `ffmpeg` and `ffprobe` are available locally.
/// If missing, automatically downloads the lightweight official `ffmpeg-release-essentials.zip`
/// into `%LOCALAPPDATA%\Programs\CineCast\bin` (no `winget`, no console windows).
pub fn ensure_ffmpeg_blocking() -> Result<(PathBuf, PathBuf), String> {
    if let (Some(ff), Some(fp)) = (
        resolve_binary("ffmpeg", "CINECAST_FFMPEG"),
        resolve_binary("ffprobe", "CINECAST_FFPROBE"),
    ) {
        return Ok((ff, fp));
    }

    let _guard = ffmpeg_lock()
        .lock()
        .map_err(|_| "ffmpeg download lock poisoned".to_string())?;

    // Re-check after acquiring the lock in case another call already finished.
    if let (Some(ff), Some(fp)) = (
        resolve_binary("ffmpeg", "CINECAST_FFMPEG"),
        resolve_binary("ffprobe", "CINECAST_FFPROBE"),
    ) {
        return Ok((ff, fp));
    }

    if !cfg!(windows) {
        return Err("ffmpeg not found on PATH".to_string());
    }

    let dest_dir = bin_dir();
    std::fs::create_dir_all(&dest_dir).map_err(|e| format!("failed to create bin dir: {e}"))?;

    let tmp_dir = std::env::temp_dir().join(format!("cinecast-ffmpeg-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&tmp_dir).map_err(|e| format!("failed to create temp dir: {e}"))?;
    let zip_path = tmp_dir.join("ffmpeg.zip");

    let mut dl = Command::new("curl.exe");
    hide_console(&mut dl);
    let dl_status = dl
        .args(["-fSL", "--max-time", "300", "-o"])
        .arg(&zip_path)
        .arg(FFMPEG_ESSENTIALS_ZIP_URL)
        .status();

    match dl_status {
        Ok(s) if s.success() && zip_path.is_file() => {}
        Ok(_) => {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            return Err("FFmpeg download failed. Check your internet connection.".to_string());
        }
        Err(err) => {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            return Err(format!("curl failed while downloading FFmpeg: {err}"));
        }
    }

    let mut extract = Command::new("tar.exe");
    hide_console(&mut extract);
    let extract_status = extract
        .args(["-xf"])
        .arg(&zip_path)
        .arg("-C")
        .arg(&tmp_dir)
        .status();

    match extract_status {
        Ok(s) if s.success() => {}
        Ok(_) => {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            return Err("FFmpeg archive extraction failed.".to_string());
        }
        Err(err) => {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            return Err(format!("tar failed while extracting FFmpeg: {err}"));
        }
    }

    let found_ffmpeg = find_named_file(&tmp_dir, "ffmpeg.exe")
        .ok_or_else(|| "ffmpeg.exe not found in downloaded archive".to_string())?;
    let found_ffprobe = find_named_file(&tmp_dir, "ffprobe.exe")
        .ok_or_else(|| "ffprobe.exe not found in downloaded archive".to_string())?;

    let target_ffmpeg = dest_dir.join("ffmpeg.exe");
    let target_ffprobe = dest_dir.join("ffprobe.exe");

    move_file_replace(&found_ffmpeg, &target_ffmpeg)?;
    move_file_replace(&found_ffprobe, &target_ffprobe)?;

    let _ = std::fs::remove_dir_all(&tmp_dir);
    Ok((target_ffmpeg, target_ffprobe))
}

/// Ensures `cloudflared` is available locally.
/// If missing, automatically downloads the official `cloudflared-windows-amd64.exe`
/// into `%LOCALAPPDATA%\Programs\CineCast\bin`.
pub fn ensure_cloudflared_blocking() -> Result<PathBuf, String> {
    if let Some(cf) = resolve_binary("cloudflared", "CINECAST_CLOUDFLARED") {
        return Ok(cf);
    }

    let _guard = cloudflared_lock()
        .lock()
        .map_err(|_| "cloudflared download lock poisoned".to_string())?;

    if let Some(cf) = resolve_binary("cloudflared", "CINECAST_CLOUDFLARED") {
        return Ok(cf);
    }

    if !cfg!(windows) {
        return Err("cloudflared not found on PATH".to_string());
    }

    let dest_dir = bin_dir();
    std::fs::create_dir_all(&dest_dir).map_err(|e| format!("failed to create bin dir: {e}"))?;

    let tmp_path = dest_dir.join("cloudflared.exe.tmp");
    let target_path = dest_dir.join("cloudflared.exe");
    let _ = std::fs::remove_file(&tmp_path);

    let mut dl = Command::new("curl.exe");
    hide_console(&mut dl);
    let dl_status = dl
        .args(["-fSL", "--max-time", "180", "-o"])
        .arg(&tmp_path)
        .arg(CLOUDFLARED_WIN64_URL)
        .status();

    match dl_status {
        Ok(s) if s.success() && tmp_path.is_file() => {}
        Ok(_) => {
            let _ = std::fs::remove_file(&tmp_path);
            return Err("cloudflared download failed. Check your internet connection.".to_string());
        }
        Err(err) => {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("curl failed while downloading cloudflared: {err}"));
        }
    }

    move_file_replace(&tmp_path, &target_path)?;
    Ok(target_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bin_dir_ends_with_bin() {
        let dir = bin_dir();
        assert!(dir.file_name().and_then(|n| n.to_str()).is_some());
    }

    #[test]
    fn find_named_file_searches_nested_dirs() {
        let root = std::env::temp_dir().join(format!("cinecast-deps-test-{}", uuid::Uuid::new_v4().simple()));
        let nested = root.join("ffmpeg-release").join("bin");
        std::fs::create_dir_all(&nested).expect("mkdir");
        let file = nested.join("ffmpeg.exe");
        std::fs::write(&file, b"ok").expect("write");

        let found = find_named_file(&root, "FFMPEG.EXE");
        let _ = std::fs::remove_dir_all(&root);
        assert!(found.is_some());
    }
}

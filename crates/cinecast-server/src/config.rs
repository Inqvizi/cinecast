use std::path::PathBuf;

use rand::Rng;
use serde::Serialize;
use uuid::Uuid;

pub const DEFAULT_SERVER_PORT: u16 = 38420;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BinaryAvailability {
    pub ffmpeg: Option<String>,
    pub ffprobe: Option<String>,
    pub cloudflared: Option<String>,
    pub mpv: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub session_id: String,
    pub preferred_port: u16,
    pub room_key: String,
    pub room_pin: String,
    pub host_token: String,
    pub temp_dir: PathBuf,
    pub binaries: BinaryAvailability,
}

impl ServerConfig {
    pub fn new_default() -> Self {
        let session_id = Uuid::new_v4().simple().to_string();
        let temp_dir = std::env::temp_dir().join(format!("cinecast-{session_id}"));
        let pin_num: u16 = rand::thread_rng().gen_range(0..10_000);
        let room_pin = format!("{pin_num:04}");

        let preferred_port = std::env::var("CINECAST_PORT")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(DEFAULT_SERVER_PORT);

        Self {
            session_id,
            preferred_port,
            room_key: Uuid::new_v4().simple().to_string(),
            room_pin,
            host_token: Uuid::new_v4().simple().to_string(),
            temp_dir,
            binaries: BinaryAvailability {
                ffmpeg: resolve_binary("ffmpeg", "CINECAST_FFMPEG")
                    .map(|p| p.to_string_lossy().into_owned()),
                ffprobe: resolve_binary("ffprobe", "CINECAST_FFPROBE")
                    .map(|p| p.to_string_lossy().into_owned()),
                cloudflared: resolve_binary("cloudflared", "CINECAST_CLOUDFLARED")
                    .map(|p| p.to_string_lossy().into_owned()),
                mpv: resolve_binary("mpv", "CINECAST_MPV")
                    .map(|p| p.to_string_lossy().into_owned()),
            },
        }
    }
}

/// Resolution order:
/// 1. Bundled sidecar / executable directory (`<exe_dir>/<name>`)
/// 2. Auto-downloaded tools directory (`<exe_dir>/bin/<name>` or `%LOCALAPPDATA%/Programs/CineCast/bin/<name>`)
/// 3. Explicit environment override (`CINECAST_FFMPEG`, etc.)
/// 4. System PATH
pub fn resolve_binary(name: &str, env_var: &str) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };

    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(dir) = current_exe.parent() {
            let candidate = dir.join(&exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
            let bin_candidate = dir.join("bin").join(&exe_name);
            if bin_candidate.is_file() {
                return Some(bin_candidate);
            }
        }
    }

    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        let candidate = PathBuf::from(local_app_data)
            .join("Programs")
            .join("CineCast")
            .join("bin")
            .join(&exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    if let Ok(override_path) = std::env::var(env_var) {
        let candidate = PathBuf::from(override_path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(&exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    None
}

/// Resolves a built Windows desktop installer so browser viewers can download it directly
/// from the host's CineCast server (`GET /api/download/desktop`).
pub fn resolve_desktop_installer() -> Option<PathBuf> {
    if let Ok(override_path) = std::env::var("CINECAST_INSTALLER") {
        let candidate = PathBuf::from(override_path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    for rel in [
        "release/CineCast-Setup.exe",
        "../release/CineCast-Setup.exe",
    ] {
        let candidate = PathBuf::from(rel);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    for dir in [
        "src-tauri/target/release/bundle/nsis",
        "target/release/bundle/nsis",
    ] {
        if let Ok(entries) = std::fs::read_dir(dir) {
            let mut exes: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                })
                .collect();
            exes.sort();
            if let Some(first) = exes.into_iter().next() {
                return Some(first);
            }
        }
    }

    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(dir) = current_exe.parent() {
            let candidate = dir.join("CineCast-Setup.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_pin_and_unique_tokens() {
        let a = ServerConfig::new_default();
        let b = ServerConfig::new_default();

        assert_eq!(a.room_pin.len(), 4);
        assert!(a.room_pin.chars().all(|c| c.is_ascii_digit()));
        assert_ne!(a.room_key, b.room_key);
        assert_ne!(a.host_token, b.host_token);
        assert_ne!(a.temp_dir, b.temp_dir);
    }
}

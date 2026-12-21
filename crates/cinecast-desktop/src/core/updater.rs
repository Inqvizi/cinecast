use std::{
    path::PathBuf,
    process::Command,
    sync::mpsc as std_mpsc,
};

use serde::Deserialize;

const REPO_LATEST_API: &str = "https://api.github.com/repos/Inqvizi/cinecast/releases/latest";
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub download_url: String,
    pub asset_name: String,
    pub release_url: String,
}

#[derive(Debug)]
pub enum UpdateEvent {
    Available(UpdateInfo),
    Downloading,
    ReadyToRestart,
    Error(String),
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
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

/// Compares two semantic version strings (ignoring leading `v`).
/// Returns `true` if `latest` is strictly newer than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let parse = |s: &str| -> Vec<u32> {
        s.trim()
            .trim_start_matches('v')
            .trim_start_matches('V')
            .split(['.', '-'])
            .take(3)
            .filter_map(|p| p.parse::<u32>().ok())
            .collect()
    };
    let cur = parse(current);
    let lat = parse(latest);
    for i in 0..3 {
        let c = cur.get(i).copied().unwrap_or(0);
        let l = lat.get(i).copied().unwrap_or(0);
        if l != c {
            return l > c;
        }
    }
    false
}

/// Checks GitHub Releases in a background thread without blocking the GPUI main loop.
pub fn spawn_update_check(tx: std_mpsc::Sender<UpdateEvent>) {
    std::thread::spawn(move || {
        let mut cmd = Command::new("curl.exe");
        hide_console(&mut cmd);
        let output = cmd
            .args([
                "-sSL",
                "--max-time",
                "10",
                "-H",
                "Accept: application/vnd.github+json",
                "-H",
                "User-Agent: CineCast-Desktop",
                REPO_LATEST_API,
            ])
            .output();

        let Ok(out) = output else { return };
        if !out.status.success() {
            return;
        }
        let Ok(rel) = serde_json::from_slice::<GithubRelease>(&out.stdout) else {
            return;
        };

        if !is_newer_version(CURRENT_VERSION, &rel.tag_name) {
            return;
        }

        // Prefer the NSIS/Inno Setup installer (`CineCast-Setup.exe`), fallback to zip.
        let asset = rel
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("CineCast-Setup.exe"))
            .or_else(|| {
                rel.assets
                    .iter()
                    .find(|a| a.name.to_ascii_lowercase().ends_with("-setup.exe"))
            })
            .or_else(|| {
                rel.assets
                    .iter()
                    .find(|a| a.name.eq_ignore_ascii_case("CineCast-GPUI-Win64.zip"))
            });

        if let Some(a) = asset {
            let _ = tx.send(UpdateEvent::Available(UpdateInfo {
                version: rel.tag_name,
                download_url: a.browser_download_url.clone(),
                asset_name: a.name.clone(),
                release_url: rel.html_url,
            }));
        }
    });
}

/// Downloads the installer/archive to `%TEMP%\cinecast-update\` and launches it.
pub fn spawn_download_and_install(info: UpdateInfo, tx: std_mpsc::Sender<UpdateEvent>) {
    std::thread::spawn(move || {
        if !info.asset_name.to_ascii_lowercase().ends_with(".exe") {
            let _ = open::that(&info.release_url);
            return;
        }

        let _ = tx.send(UpdateEvent::Downloading);
        let dir = std::env::temp_dir().join("cinecast-update");
        if let Err(err) = std::fs::create_dir_all(&dir) {
            let _ = tx.send(UpdateEvent::Error(err.to_string()));
            return;
        }
        let target: PathBuf = dir.join(&info.asset_name);

        let mut cmd = Command::new("curl.exe");
        hide_console(&mut cmd);
        let status = cmd
            .args(["-fSL", "--max-time", "120", "-o"])
            .arg(&target)
            .arg(&info.download_url)
            .status();

        match status {
            Ok(s) if s.success() && target.is_file() => {
                let mut installer = Command::new(&target);
                #[cfg(windows)]
                {
                    installer.args(["/S"]);
                }
                if let Err(err) = installer.spawn() {
                    let _ = tx.send(UpdateEvent::Error(format!("failed to run installer: {err}")));
                    return;
                }
                let _ = tx.send(UpdateEvent::ReadyToRestart);
            }
            Ok(_) => {
                let _ = tx.send(UpdateEvent::Error("update download failed".into()));
            }
            Err(err) => {
                let _ = tx.send(UpdateEvent::Error(format!("curl failed: {err}")));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags_correctly() {
        assert!(is_newer_version("0.2.0", "v0.2.1"));
        assert!(is_newer_version("0.2.0", "v0.3.0"));
        assert!(is_newer_version("0.2.0", "1.0.0"));
        assert!(!is_newer_version("0.2.0", "v0.2.0"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
    }
}

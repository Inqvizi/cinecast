use std::path::{Path, PathBuf};

use tokio::process::Command;
use tracing::{debug, warn};

use crate::{error::AppError, process::hide_console};

/// Converts SRT subtitle text into WebVTT format.
pub fn srt_to_vtt(input: &str) -> String {
    let stripped = input.strip_prefix('\u{feff}').unwrap_or(input);
    let normalized = stripped.replace("\r\n", "\n").replace('\r', "\n");

    let mut out = String::with_capacity(normalized.len() + 16);
    out.push_str("WEBVTT\n\n");

    for line in normalized.lines() {
        if line.contains("-->") {
            let converted = line.replace(',', ".");
            out.push_str(&converted);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }

    out
}

/// Extracts an embedded text subtitle stream into a WebVTT file on demand.
pub async fn extract_embedded_subtitle(
    ffmpeg_path: &str,
    media_path: &Path,
    subtitle_index: usize,
    output_path: &Path,
) -> Result<(), AppError> {
    if output_path.is_file() {
        return Ok(());
    }

    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut cmd = Command::new(ffmpeg_path);
    hide_console(&mut cmd);
    let status = cmd
        .args(["-y", "-i"])
        .arg(media_path)
        .args(["-map", &format!("0:s:{subtitle_index}"), "-f", "webvtt"])
        .arg(output_path)
        .kill_on_drop(true)
        .status()
        .await
        .map_err(|err| AppError::Internal(format!("failed to run ffmpeg for subtitles: {err}")))?;

    if !status.success() {
        warn!(
            index = subtitle_index,
            "subtitle extraction exited non-zero"
        );
        return Err(AppError::Internal(
            "failed to extract subtitle track".into(),
        ));
    }

    debug!(index = subtitle_index, path = %output_path.display(), "extracted embedded subtitle");
    Ok(())
}

pub fn save_external_subtitle(
    dir: &Path,
    id: &str,
    raw_content: &str,
    is_vtt: bool,
) -> Result<PathBuf, AppError> {
    std::fs::create_dir_all(dir)?;
    let vtt = if is_vtt {
        raw_content.to_string()
    } else {
        srt_to_vtt(raw_content)
    };
    let path = dir.join(format!("{id}.vtt"));
    std::fs::write(&path, vtt.as_bytes())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_srt_with_bom_and_crlf_to_vtt() {
        let srt = "\u{feff}1\r\n00:01:02,345 --> 00:01:05,678\r\nHello world\r\n\r\n2\r\n00:01:06,000 --> 00:01:08,500\r\nLine two";
        let vtt = srt_to_vtt(srt);

        assert!(vtt.starts_with("WEBVTT\n\n"));
        assert!(vtt.contains("00:01:02.345 --> 00:01:05.678"));
        assert!(vtt.contains("00:01:06.000 --> 00:01:08.500"));
        assert!(!vtt.contains('\u{feff}'));
        assert!(!vtt.contains('\r'));
    }
}

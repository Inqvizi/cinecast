use std::{path::Path, process::Stdio};

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::{error::AppError, process::hide_console};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoStreamInfo {
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub transcoding: bool,
    pub video_encoder: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioTrackInfo {
    pub index: usize,
    pub stream_index: usize,
    pub codec: String,
    pub language: String,
    pub title: String,
    pub channels: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleTrackInfo {
    pub id: String,
    pub source: &'static str,
    pub index: Option<usize>,
    pub language: String,
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub file_name: String,
    pub duration: f64,
    pub revision: u64,
    pub hls_start_offset: f64,
    pub hls_generation: u64,
    pub video: VideoStreamInfo,
    pub audio_tracks: Vec<AudioTrackInfo>,
    pub subtitles: Vec<SubtitleTrackInfo>,
}

#[derive(Debug, Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    streams: Vec<FfprobeStream>,
    #[serde(default)]
    format: FfprobeFormat,
}

#[derive(Debug, Deserialize, Default)]
struct FfprobeFormat {
    #[serde(default)]
    duration: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FfprobeStream {
    #[serde(default)]
    index: usize,
    #[serde(default)]
    codec_type: Option<String>,
    #[serde(default)]
    codec_name: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    r_frame_rate: Option<String>,
    #[serde(default)]
    channels: Option<u32>,
    #[serde(default)]
    tags: Option<FfprobeTags>,
}

#[derive(Debug, Deserialize, Default)]
struct FfprobeTags {
    language: Option<String>,
    title: Option<String>,
}

pub async fn probe_media(
    ffprobe_path: &str,
    file_path: &Path,
    revision: u64,
) -> Result<MediaInfo, AppError> {
    let mut cmd = Command::new(ffprobe_path);
    hide_console(&mut cmd);
    let output = cmd
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(file_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|err| AppError::Internal(format!("failed to execute ffprobe: {err}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AppError::BadRequest(format!(
            "ffprobe failed: {}",
            stderr.trim()
        )));
    }

    let parsed: FfprobeOutput = serde_json::from_slice(&output.stdout)
        .map_err(|err| AppError::Internal(format!("invalid ffprobe json: {err}")))?;

    let duration = parsed
        .format
        .duration
        .as_deref()
        .and_then(|d| d.parse::<f64>().ok())
        .unwrap_or(0.0);

    let mut video = None;
    let mut audio_tracks = Vec::new();
    let mut subtitles = Vec::new();
    let mut audio_idx = 0usize;
    let mut sub_idx = 0usize;

    for stream in parsed.streams {
        let codec_type = stream.codec_type.as_deref().unwrap_or("");
        let codec_name = stream.codec_name.unwrap_or_else(|| "unknown".to_string());
        let lang = stream
            .tags
            .as_ref()
            .and_then(|t| t.language.clone())
            .unwrap_or_else(|| "und".to_string());
        let title = stream
            .tags
            .as_ref()
            .and_then(|t| t.title.clone())
            .unwrap_or_default();

        match codec_type {
            "video" if video.is_none() => {
                video = Some(VideoStreamInfo {
                    codec: codec_name,
                    width: stream.width.unwrap_or(0),
                    height: stream.height.unwrap_or(0),
                    fps: parse_fps(stream.r_frame_rate.as_deref()),
                    transcoding: false,
                    video_encoder: "copy".to_string(),
                });
            }
            "audio" => {
                let label = if title.is_empty() {
                    format!("Track {} ({})", audio_idx + 1, lang.to_uppercase())
                } else {
                    title
                };
                audio_tracks.push(AudioTrackInfo {
                    index: audio_idx,
                    stream_index: stream.index,
                    codec: codec_name,
                    language: lang,
                    title: label,
                    channels: stream.channels.unwrap_or(2),
                });
                audio_idx += 1;
            }
            "subtitle" => {
                if is_text_subtitle(&codec_name) {
                    let label = if title.is_empty() {
                        format!("Sub {} ({})", sub_idx + 1, lang.to_uppercase())
                    } else {
                        title
                    };
                    subtitles.push(SubtitleTrackInfo {
                        id: format!("emb-{sub_idx}"),
                        source: "embedded",
                        index: Some(sub_idx),
                        language: lang,
                        title: label,
                        url: format!("/api/subtitles/embedded/{sub_idx}?rev={revision}"),
                    });
                }
                sub_idx += 1;
            }
            _ => {}
        }
    }

    let video = video.ok_or_else(|| AppError::BadRequest("no video stream found".into()))?;
    let file_name = file_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "media".to_string());

    Ok(MediaInfo {
        file_name,
        duration,
        revision,
        hls_start_offset: 0.0,
        hls_generation: 0,
        video,
        audio_tracks,
        subtitles,
    })
}

fn is_text_subtitle(codec: &str) -> bool {
    matches!(
        codec,
        "subrip" | "srt" | "ass" | "ssa" | "webvtt" | "mov_text" | "text"
    )
}

fn parse_fps(raw: Option<&str>) -> f64 {
    let Some(s) = raw else { return 0.0 };
    if let Some((num, den)) = s.split_once('/') {
        let n = num.parse::<f64>().unwrap_or(0.0);
        let d = den.parse::<f64>().unwrap_or(1.0);
        if d > 0.0 {
            return (n / d * 100.0).round() / 100.0;
        }
    }
    s.parse::<f64>().unwrap_or(0.0)
}

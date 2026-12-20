use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use tokio::{
    process::Command,
    sync::{OnceCell, RwLock},
};
use tracing::{info, warn};
use uuid::Uuid;

static CACHED_H264_ENCODER: OnceCell<String> = OnceCell::const_new();

use crate::{
    error::AppError,
    media::{
        probe::{probe_media, MediaInfo, SubtitleTrackInfo},
        subtitles::{extract_embedded_subtitle, save_external_subtitle},
    },
    process::ProcessRegistry,
};

struct MediaSession {
    source_path: PathBuf,
    work_dir: PathBuf,
    info: MediaInfo,
    started_audio: HashSet<usize>,
}

pub struct MediaSessionManager {
    session: RwLock<Option<MediaSession>>,
}

impl Default for MediaSessionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaSessionManager {
    pub fn new() -> Self {
        Self { session: RwLock::new(None) }
    }

    pub async fn load_file(
        &self,
        ffmpeg_path: &str,
        ffprobe_path: &str,
        temp_root: &Path,
        processes: &ProcessRegistry,
        file_path: PathBuf,
        revision: u64,
    ) -> Result<MediaInfo, AppError> {
        if !file_path.is_file() {
            return Err(AppError::NotFound("media file does not exist".into()));
        }

        // Stop any running HLS jobs and clean previous media directory.
        let prev_info = {
            let mut guard = self.session.write().await;
            guard.take()
        };
        if let Some(prev) = prev_info {
            processes.kill_by_key("hls-video").await;
            for idx in prev.started_audio {
                processes.kill_by_key(&format!("hls-audio-{idx}")).await;
            }
            ProcessRegistry::cleanup_temp_dir(&prev.work_dir);
        }

        let mut info = probe_media(ffprobe_path, &file_path, revision).await?;
        let work_dir = temp_root.join(format!("media-{revision}"));
        let video_dir = work_dir.join("video");
        std::fs::create_dir_all(&video_dir)?;
        std::fs::create_dir_all(work_dir.join("subs"))?;
        std::fs::create_dir_all(work_dir.join("external"))?;

        let playlist = video_dir.join("index.m3u8");
        let seg_pattern = video_dir.join("seg_%05d.ts");

        let transcode = needs_h264_transcode(&info.video.codec);
        let encoder = if transcode { detect_h264_encoder(ffmpeg_path).await } else { "copy" };
        info.video.transcoding = transcode;
        info.video.video_encoder = encoder.to_string();

        let mut cmd = Command::new(ffmpeg_path);
        cmd.args(["-y", "-i"]).arg(&file_path).args(["-map", "0:v:0", "-an", "-sn"]);
        append_video_encoder_args(&mut cmd, encoder);
        cmd.args([
            "-f",
            "hls",
            "-hls_time",
            "4",
            "-hls_list_size",
            "0",
            "-hls_playlist_type",
            "event",
            "-hls_flags",
            "independent_segments",
            "-start_number",
            "0",
            "-hls_segment_filename",
        ])
        .arg(&seg_pattern)
        .arg(&playlist)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);

        let child = cmd
            .spawn()
            .map_err(|err| AppError::Internal(format!("failed to spawn ffmpeg video: {err}")))?;

        processes.register("hls-video".into(), child).await;
        wait_for_file(&playlist, Duration::from_secs(10)).await;

        let mut started_audio = HashSet::new();
        if !info.audio_tracks.is_empty() {
            let audio_dir = work_dir.join("audio-0");
            if let Err(err) =
                spawn_audio_track(ffmpeg_path, processes, &file_path, 0, &audio_dir).await
            {
                warn!(error = %err, "failed to pre-warm audio track 0");
            } else {
                started_audio.insert(0);
            }
        }

        info!(
            file = %info.file_name,
            rev = revision,
            codec = %info.video.codec,
            encoder = %info.video.video_encoder,
            "loaded Cinema Mode media session"
        );

        {
            let mut guard = self.session.write().await;
            *guard = Some(MediaSession {
                source_path: file_path,
                work_dir,
                info: info.clone(),
                started_audio,
            });
        }

        Ok(info)
    }

    pub async fn get_info(&self) -> Option<MediaInfo> {
        let guard = self.session.read().await;
        guard.as_ref().map(|s| s.info.clone())
    }

    pub async fn master_playlist(&self) -> Result<String, AppError> {
        let guard = self.session.read().await;
        let session = guard.as_ref().ok_or_else(|| AppError::NotFound("no active media".into()))?;
        Ok(render_master_playlist(&session.info))
    }

    pub async fn video_segment_path(&self, file: &str) -> Result<PathBuf, AppError> {
        validate_safe_filename(file)?;
        let guard = self.session.read().await;
        let session = guard.as_ref().ok_or_else(|| AppError::NotFound("no active media".into()))?;
        Ok(session.work_dir.join("video").join(file))
    }

    pub async fn ensure_and_get_audio_path(
        &self,
        ffmpeg_path: &str,
        processes: &ProcessRegistry,
        track_idx: usize,
        file: &str,
    ) -> Result<PathBuf, AppError> {
        validate_safe_filename(file)?;

        let (needs_spawn, source_path, audio_dir) = {
            let mut guard = self.session.write().await;
            let session =
                guard.as_mut().ok_or_else(|| AppError::NotFound("no active media".into()))?;
            if track_idx >= session.info.audio_tracks.len() {
                return Err(AppError::NotFound("audio track not found".into()));
            }
            let dir = session.work_dir.join(format!("audio-{track_idx}"));
            let first = session.started_audio.insert(track_idx);
            (first, session.source_path.clone(), dir)
        };

        if needs_spawn {
            spawn_audio_track(ffmpeg_path, processes, &source_path, track_idx, &audio_dir).await?;
        }

        Ok(audio_dir.join(file))
    }

    pub async fn embedded_subtitle_path(
        &self,
        ffmpeg_path: &str,
        sub_idx: usize,
    ) -> Result<PathBuf, AppError> {
        let (source_path, out_path) = {
            let guard = self.session.read().await;
            let session =
                guard.as_ref().ok_or_else(|| AppError::NotFound("no active media".into()))?;
            let valid = session
                .info
                .subtitles
                .iter()
                .any(|s| s.source == "embedded" && s.index == Some(sub_idx));
            if !valid {
                return Err(AppError::NotFound("subtitle track not found".into()));
            }
            (
                session.source_path.clone(),
                session.work_dir.join("subs").join(format!("{sub_idx}.vtt")),
            )
        };

        extract_embedded_subtitle(ffmpeg_path, &source_path, sub_idx, &out_path).await?;
        Ok(out_path)
    }

    pub async fn add_external_subtitle(
        &self,
        title: String,
        raw_content: &str,
        is_vtt: bool,
    ) -> Result<SubtitleTrackInfo, AppError> {
        let id = Uuid::new_v4().simple().to_string();
        let mut guard = self.session.write().await;
        let session = guard.as_mut().ok_or_else(|| AppError::NotFound("no active media".into()))?;
        let dir = session.work_dir.join("external");
        save_external_subtitle(&dir, &id, raw_content, is_vtt)?;

        let track = SubtitleTrackInfo {
            id: id.clone(),
            source: "external",
            index: None,
            language: "ext".to_string(),
            title,
            url: format!("/api/subtitles/external/{id}"),
        };
        session.info.subtitles.push(track.clone());
        Ok(track)
    }

    pub async fn external_subtitle_path(&self, id: &str) -> Result<PathBuf, AppError> {
        validate_safe_filename(id)?;
        let guard = self.session.read().await;
        let session = guard.as_ref().ok_or_else(|| AppError::NotFound("no active media".into()))?;
        let path = session.work_dir.join("external").join(format!("{id}.vtt"));
        if !path.is_file() {
            return Err(AppError::NotFound("external subtitle not found".into()));
        }
        Ok(path)
    }
}

pub fn render_master_playlist(info: &MediaInfo) -> String {
    let mut lines = vec!["#EXTM3U".to_string(), "#EXT-X-VERSION:4".to_string()];
    let rev = info.revision;

    for (i, audio) in info.audio_tracks.iter().enumerate() {
        let default_flag = if i == 0 { "YES" } else { "NO" };
        let safe_name = audio.title.replace('"', "'");
        let safe_lang = audio.language.replace('"', "");
        lines.push(format!(
            "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"audio\",NAME=\"{safe_name}\",LANGUAGE=\"{safe_lang}\",DEFAULT={default_flag},AUTOSELECT=YES,URI=\"/hls/audio/{}/index.m3u8?rev={rev}\"",
            audio.index
        ));
    }

    let res = if info.video.width > 0 && info.video.height > 0 {
        format!(",RESOLUTION={}x{}", info.video.width, info.video.height)
    } else {
        String::new()
    };

    if info.audio_tracks.is_empty() {
        lines.push(format!("#EXT-X-STREAM-INF:BANDWIDTH=6000000{res}"));
    } else {
        lines.push(format!("#EXT-X-STREAM-INF:BANDWIDTH=6000000,AUDIO=\"audio\"{res}"));
    }
    lines.push(format!("/hls/video/index.m3u8?rev={rev}"));

    lines.join("\n") + "\n"
}

pub fn validate_safe_filename(name: &str) -> Result<(), AppError> {
    if name.is_empty() || name.contains("..") || name.contains('/') || name.contains('\\') {
        return Err(AppError::BadRequest("invalid filename".into()));
    }
    Ok(())
}

pub fn needs_h264_transcode(codec: &str) -> bool {
    !codec.eq_ignore_ascii_case("h264")
}

fn append_video_encoder_args(cmd: &mut Command, encoder: &str) {
    match encoder {
        "copy" => {
            cmd.args(["-c:v", "copy"]);
        }
        "h264_nvenc" => {
            cmd.args([
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p4",
                "-rc",
                "vbr",
                "-cq",
                "23",
                "-b:v",
                "0",
                "-pix_fmt",
                "yuv420p",
                "-g",
                "48",
                "-keyint_min",
                "48",
                "-sc_threshold",
                "0",
            ]);
        }
        "h264_amf" => {
            cmd.args([
                "-c:v",
                "h264_amf",
                "-quality",
                "speed",
                "-rc",
                "cqp",
                "-qp_i",
                "23",
                "-qp_p",
                "23",
                "-pix_fmt",
                "yuv420p",
                "-g",
                "48",
                "-keyint_min",
                "48",
                "-sc_threshold",
                "0",
            ]);
        }
        "h264_qsv" => {
            cmd.args([
                "-c:v",
                "h264_qsv",
                "-preset",
                "veryfast",
                "-global_quality",
                "23",
                "-pix_fmt",
                "yuv420p",
                "-g",
                "48",
                "-keyint_min",
                "48",
                "-sc_threshold",
                "0",
            ]);
        }
        _ => {
            cmd.args([
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "23",
                "-tune",
                "zerolatency",
                "-pix_fmt",
                "yuv420p",
                "-g",
                "48",
                "-keyint_min",
                "48",
                "-sc_threshold",
                "0",
            ]);
        }
    }
}

async fn detect_h264_encoder(ffmpeg_path: &str) -> &'static str {
    let selected = CACHED_H264_ENCODER
        .get_or_init(|| async {
            for candidate in ["h264_nvenc", "h264_amf", "h264_qsv"] {
                if probe_encoder(ffmpeg_path, candidate).await {
                    info!(encoder = candidate, "selected hardware H.264 encoder");
                    return candidate.to_string();
                }
            }
            info!("no hardware H.264 encoder available, falling back to libx264");
            "libx264".to_string()
        })
        .await;
    selected.as_str()
}

async fn probe_encoder(ffmpeg_path: &str, encoder: &str) -> bool {
    let fut = Command::new(ffmpeg_path)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=0.1:size=640x360:rate=24",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            encoder,
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status();

    matches!(tokio::time::timeout(Duration::from_secs(3), fut).await, Ok(Ok(status)) if status.success())
}

async fn spawn_audio_track(
    ffmpeg_path: &str,
    processes: &ProcessRegistry,
    source_path: &Path,
    track_idx: usize,
    audio_dir: &Path,
) -> Result<(), AppError> {
    std::fs::create_dir_all(audio_dir)?;
    let playlist = audio_dir.join("index.m3u8");
    let seg_pattern = audio_dir.join("seg_%05d.ts");
    let child = Command::new(ffmpeg_path)
        .args(["-y", "-i"])
        .arg(source_path)
        .args([
            "-map",
            &format!("0:a:{track_idx}"),
            "-vn",
            "-sn",
            "-c:a",
            "aac",
            "-ac",
            "2",
            "-b:a",
            "192k",
            "-f",
            "hls",
            "-hls_time",
            "4",
            "-hls_list_size",
            "0",
            "-hls_playlist_type",
            "event",
            "-hls_flags",
            "independent_segments",
            "-start_number",
            "0",
            "-hls_segment_filename",
        ])
        .arg(&seg_pattern)
        .arg(&playlist)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| {
            AppError::Internal(format!("failed to spawn ffmpeg audio {track_idx}: {err}"))
        })?;

    processes.register(format!("hls-audio-{track_idx}"), child).await;
    wait_for_file(&playlist, Duration::from_secs(8)).await;
    Ok(())
}

async fn wait_for_file(path: &Path, timeout: Duration) {
    let start = tokio::time::Instant::now();
    while start.elapsed() < timeout {
        if let Ok(meta) = tokio::fs::metadata(path).await {
            if meta.len() > 0 {
                return;
            }
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::probe::{AudioTrackInfo, VideoStreamInfo};

    #[test]
    fn renders_dynamic_master_playlist_with_audio_groups() {
        let info = MediaInfo {
            file_name: "movie.mkv".into(),
            duration: 120.0,
            revision: 3,
            video: VideoStreamInfo {
                codec: "h264".into(),
                width: 1920,
                height: 1080,
                fps: 24.0,
                transcoding: false,
                video_encoder: "copy".into(),
            },
            audio_tracks: vec![
                AudioTrackInfo {
                    index: 0,
                    stream_index: 1,
                    codec: "ac3".into(),
                    language: "eng".into(),
                    title: "English".into(),
                    channels: 6,
                },
                AudioTrackInfo {
                    index: 1,
                    stream_index: 2,
                    codec: "aac".into(),
                    language: "ukr".into(),
                    title: "Ukrainian".into(),
                    channels: 2,
                },
            ],
            subtitles: vec![],
        };

        let m3u8 = render_master_playlist(&info);
        assert!(m3u8.contains("GROUP-ID=\"audio\""));
        assert!(m3u8.contains("NAME=\"English\""));
        assert!(m3u8.contains("NAME=\"Ukrainian\""));
        assert!(m3u8.contains("/hls/audio/0/index.m3u8?rev=3"));
        assert!(m3u8.contains("/hls/audio/1/index.m3u8?rev=3"));
        assert!(m3u8.contains("/hls/video/index.m3u8?rev=3"));
    }

    #[test]
    fn blocks_path_traversal_filenames() {
        assert!(validate_safe_filename("seg_00001.ts").is_ok());
        assert!(validate_safe_filename("index.m3u8").is_ok());
        assert!(validate_safe_filename("../secret.txt").is_err());
        assert!(validate_safe_filename("foo/bar.ts").is_err());
        assert!(validate_safe_filename("foo\\bar.ts").is_err());
        assert!(validate_safe_filename("").is_err());
    }

    #[test]
    fn detects_codecs_requiring_h264_transcode() {
        assert!(!needs_h264_transcode("h264"));
        assert!(!needs_h264_transcode("H264"));
        assert!(needs_h264_transcode("hevc"));
        assert!(needs_h264_transcode("av1"));
        assert!(needs_h264_transcode("vp9"));
    }
}

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde::Serialize;
use tokio::{
    process::Command,
    sync::{Mutex, OnceCell, RwLock},
};
use tracing::{info, warn};
use uuid::Uuid;

use crate::{
    error::AppError,
    media::{
        probe::{probe_media, MediaInfo, SubtitleTrackInfo},
        subtitles::{extract_embedded_subtitle, save_external_subtitle},
    },
    process::{hide_console, ProcessRegistry},
};

static CACHED_H264_ENCODER: OnceCell<String> = OnceCell::const_new();

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HlsStateInfo {
    pub restarted: bool,
    pub hls_start_offset: f64,
    pub hls_generation: u64,
}

struct MediaSession {
    source_path: PathBuf,
    work_dir: PathBuf,
    info: MediaInfo,
    hls_started: bool,
    hls_start_offset: f64,
    hls_generation: u64,
    started_audio: HashSet<usize>,
}

pub struct MediaSessionManager {
    session: RwLock<Option<MediaSession>>,
    hls_lock: Mutex<()>,
    subtitle_lock: Mutex<()>,
}

impl Default for MediaSessionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaSessionManager {
    pub fn new() -> Self {
        Self {
            session: RwLock::new(None),
            hls_lock: Mutex::new(()),
            subtitle_lock: Mutex::new(()),
        }
    }

    /// Loads a local media file using ONLY `ffprobe` (<0.5s).
    /// `ffmpeg` for HLS is spawned lazily on the first browser HLS request.
    pub async fn load_file(
        &self,
        ffprobe_path: &str,
        temp_root: &Path,
        processes: &ProcessRegistry,
        file_path: PathBuf,
        revision: u64,
    ) -> Result<MediaInfo, AppError> {
        if !file_path.is_file() {
            return Err(AppError::NotFound("media file does not exist".into()));
        }

        let _hls_guard = self.hls_lock.lock().await;

        let prev_info = {
            let mut guard = self.session.write().await;
            guard.take()
        };
        if let Some(prev) = prev_info {
            kill_hls_processes(processes, &prev.started_audio).await;
            ProcessRegistry::cleanup_temp_dir(&prev.work_dir);
        }

        let info = probe_media(ffprobe_path, &file_path, revision).await?;
        let work_dir = temp_root.join(format!("media-{revision}"));
        std::fs::create_dir_all(work_dir.join("subs"))?;
        std::fs::create_dir_all(work_dir.join("external"))?;

        info!(
            file = %info.file_name,
            rev = revision,
            codec = %info.video.codec,
            "loaded Cinema Mode media session (lazy HLS, ready for direct HTTP Range)"
        );

        {
            let mut guard = self.session.write().await;
            *guard = Some(MediaSession {
                source_path: file_path,
                work_dir,
                info: info.clone(),
                hls_started: false,
                hls_start_offset: 0.0,
                hls_generation: 0,
                started_audio: HashSet::new(),
            });
        }

        Ok(info)
    }

    pub async fn source_path(&self) -> Result<PathBuf, AppError> {
        let guard = self.session.read().await;
        guard
            .as_ref()
            .map(|s| s.source_path.clone())
            .ok_or_else(|| AppError::NotFound("no active media".into()))
    }

    pub async fn get_info(&self) -> Option<MediaInfo> {
        let guard = self.session.read().await;
        guard.as_ref().map(|s| s.info.clone())
    }

    pub async fn is_hls_started(&self) -> bool {
        let guard = self.session.read().await;
        guard.as_ref().is_some_and(|s| s.hls_started)
    }

    /// Lazily starts HLS `ffmpeg` pipeline if it hasn't been started yet, or restarts
    /// it when `requested_start` is explicitly provided outside the generated window.
    pub async fn ensure_hls_started(
        &self,
        ffmpeg_path: &str,
        processes: &ProcessRegistry,
        requested_start: Option<f64>,
    ) -> Result<HlsStateInfo, AppError> {
        if let Some(start) = requested_start {
            return self.restart_hls_at(ffmpeg_path, processes, start).await;
        }

        {
            let guard = self.session.read().await;
            let session = guard
                .as_ref()
                .ok_or_else(|| AppError::NotFound("no active media".into()))?;
            if session.hls_started {
                return Ok(HlsStateInfo {
                    restarted: false,
                    hls_start_offset: session.hls_start_offset,
                    hls_generation: session.hls_generation,
                });
            }
        }

        self.start_hls_internal(ffmpeg_path, processes, 0.0).await
    }

    /// Restarts the HLS `ffmpeg` processes using input seeking (`-ss <offset_sec>`)
    /// if `offset_sec` falls outside the already-generated HLS playlist window.
    pub async fn restart_hls_at(
        &self,
        ffmpeg_path: &str,
        processes: &ProcessRegistry,
        offset_sec: f64,
    ) -> Result<HlsStateInfo, AppError> {
        let target = offset_sec.max(0.0);

        let check = {
            let guard = self.session.read().await;
            let session = guard
                .as_ref()
                .ok_or_else(|| AppError::NotFound("no active media".into()))?;
            if !session.hls_started {
                None
            } else {
                let playlist_path = session
                    .work_dir
                    .join(format!("hls-{}", session.hls_generation))
                    .join("video")
                    .join("index.m3u8");
                Some((
                    session.hls_start_offset,
                    session.hls_generation,
                    playlist_path,
                ))
            }
        };

        if let Some((start_offset, gen, playlist_path)) = check {
            let generated_dur = tokio::fs::read_to_string(&playlist_path)
                .await
                .map(|txt| parse_playlist_duration(&txt))
                .unwrap_or(0.0);

            if !needs_hls_restart(target, start_offset, generated_dur) {
                return Ok(HlsStateInfo {
                    restarted: false,
                    hls_start_offset: start_offset,
                    hls_generation: gen,
                });
            }
        }

        self.start_hls_internal(ffmpeg_path, processes, target)
            .await
    }

    async fn start_hls_internal(
        &self,
        ffmpeg_path: &str,
        processes: &ProcessRegistry,
        offset_sec: f64,
    ) -> Result<HlsStateInfo, AppError> {
        let _hls_guard = self.hls_lock.lock().await;

        let (
            source_path,
            old_hls_dir,
            new_hls_dir,
            old_audio,
            new_gen,
            video_codec,
            has_audio,
            clamped_offset,
        ) = {
            let guard = self.session.read().await;
            let session = guard
                .as_ref()
                .ok_or_else(|| AppError::NotFound("no active media".into()))?;
            let max_dur = if session.info.duration > 1.0 {
                (session.info.duration - 1.0).max(0.0)
            } else {
                offset_sec
            };
            let clamped = offset_sec.clamp(0.0, max_dur);
            let old_gen = session.hls_generation;
            let new_gen = if session.hls_started {
                old_gen.saturating_add(1)
            } else {
                old_gen.max(1)
            };
            let old_dir = if session.hls_started {
                Some(session.work_dir.join(format!("hls-{old_gen}")))
            } else {
                None
            };
            let new_dir = session.work_dir.join(format!("hls-{new_gen}"));
            (
                session.source_path.clone(),
                old_dir,
                new_dir,
                session.started_audio.clone(),
                new_gen,
                session.info.video.codec.clone(),
                !session.info.audio_tracks.is_empty(),
                clamped,
            )
        };

        kill_hls_processes(processes, &old_audio).await;
        if let Some(dir) = old_hls_dir {
            ProcessRegistry::cleanup_temp_dir(&dir);
        }

        let video_dir = new_hls_dir.join("video");
        std::fs::create_dir_all(&video_dir)?;
        let playlist = video_dir.join("index.m3u8");
        let seg_pattern = video_dir.join("seg_%05d.ts");

        let transcode = needs_h264_transcode(&video_codec);
        let encoder = if transcode {
            detect_h264_encoder(ffmpeg_path).await
        } else {
            "copy"
        };

        let mut cmd = Command::new(ffmpeg_path);
        hide_console(&mut cmd);
        cmd.arg("-y");
        if clamped_offset > 0.5 {
            cmd.args(["-ss", &format!("{clamped_offset:.3}")]);
        }
        cmd.arg("-i")
            .arg(&source_path)
            .args(["-map", "0:v:0", "-an", "-sn"]);
        append_video_encoder_args(&mut cmd, encoder);
        if clamped_offset > 0.5 {
            cmd.args(["-avoid_negative_ts", "make_zero"]);
        }
        cmd.args([
            "-f",
            "hls",
            "-hls_time",
            "2",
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
        if has_audio {
            let audio_dir = new_hls_dir.join("audio-0");
            if let Err(err) = spawn_audio_track(
                ffmpeg_path,
                processes,
                &source_path,
                0,
                &audio_dir,
                clamped_offset,
            )
            .await
            {
                warn!(error = %err, "failed to pre-warm audio track 0");
            } else {
                started_audio.insert(0);
            }
        }

        info!(
            codec = %video_codec,
            encoder = encoder,
            gen = new_gen,
            start_offset = clamped_offset,
            "started lazy HLS pipeline"
        );

        {
            let mut guard = self.session.write().await;
            if let Some(session) = guard.as_mut() {
                session.hls_started = true;
                session.hls_start_offset = clamped_offset;
                session.hls_generation = new_gen;
                session.started_audio = started_audio;
                session.info.video.transcoding = transcode;
                session.info.video.video_encoder = encoder.to_string();
                session.info.hls_start_offset = clamped_offset;
                session.info.hls_generation = new_gen;
            }
        }

        Ok(HlsStateInfo {
            restarted: true,
            hls_start_offset: clamped_offset,
            hls_generation: new_gen,
        })
    }

    pub async fn master_playlist(&self) -> Result<String, AppError> {
        let guard = self.session.read().await;
        let session = guard
            .as_ref()
            .ok_or_else(|| AppError::NotFound("no active media".into()))?;
        Ok(render_master_playlist(&session.info))
    }

    pub async fn video_segment_path(&self, file: &str) -> Result<PathBuf, AppError> {
        validate_safe_filename(file)?;
        let guard = self.session.read().await;
        let session = guard
            .as_ref()
            .ok_or_else(|| AppError::NotFound("no active media".into()))?;
        Ok(session
            .work_dir
            .join(format!("hls-{}", session.hls_generation))
            .join("video")
            .join(file))
    }

    pub async fn ensure_and_get_audio_path(
        &self,
        ffmpeg_path: &str,
        processes: &ProcessRegistry,
        track_idx: usize,
        file: &str,
    ) -> Result<PathBuf, AppError> {
        validate_safe_filename(file)?;

        let (needs_spawn, source_path, audio_dir, offset_sec) = {
            let mut guard = self.session.write().await;
            let session = guard
                .as_mut()
                .ok_or_else(|| AppError::NotFound("no active media".into()))?;
            if track_idx >= session.info.audio_tracks.len() {
                return Err(AppError::NotFound("audio track not found".into()));
            }
            let dir = session
                .work_dir
                .join(format!("hls-{}", session.hls_generation))
                .join(format!("audio-{track_idx}"));
            let first = session.started_audio.insert(track_idx);
            (
                first,
                session.source_path.clone(),
                dir,
                session.hls_start_offset,
            )
        };

        if needs_spawn {
            spawn_audio_track(
                ffmpeg_path,
                processes,
                &source_path,
                track_idx,
                &audio_dir,
                offset_sec,
            )
            .await?;
        }

        Ok(audio_dir.join(file))
    }

    pub async fn embedded_subtitle_path(
        &self,
        ffmpeg_path: &str,
        sub_idx: usize,
    ) -> Result<PathBuf, AppError> {
        // Serialize embedded subtitle extraction so concurrent requests don't spawn
        // duplicate ffmpeg processes hammering the same MKV file.
        let _sub_guard = self.subtitle_lock.lock().await;
        let (source_path, out_path) = {
            let guard = self.session.read().await;
            let session = guard
                .as_ref()
                .ok_or_else(|| AppError::NotFound("no active media".into()))?;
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
        let session = guard
            .as_mut()
            .ok_or_else(|| AppError::NotFound("no active media".into()))?;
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
        let session = guard
            .as_ref()
            .ok_or_else(|| AppError::NotFound("no active media".into()))?;
        let path = session.work_dir.join("external").join(format!("{id}.vtt"));
        if !path.is_file() {
            return Err(AppError::NotFound("external subtitle not found".into()));
        }
        Ok(path)
    }
}

async fn kill_hls_processes(processes: &ProcessRegistry, started_audio: &HashSet<usize>) {
    processes.kill_by_key("hls-video").await;
    for idx in started_audio {
        processes.kill_by_key(&format!("hls-audio-{idx}")).await;
    }
}

pub fn render_master_playlist(info: &MediaInfo) -> String {
    let mut lines = vec!["#EXTM3U".to_string(), "#EXT-X-VERSION:4".to_string()];
    let rev = info.revision;
    let gen = info.hls_generation;

    for (i, audio) in info.audio_tracks.iter().enumerate() {
        let default_flag = if i == 0 { "YES" } else { "NO" };
        let safe_name = audio.title.replace('"', "'");
        let safe_lang = audio.language.replace('"', "");
        lines.push(format!(
            "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"audio\",NAME=\"{safe_name}\",LANGUAGE=\"{safe_lang}\",DEFAULT={default_flag},AUTOSELECT=YES,URI=\"/hls/audio/{}/index.m3u8?rev={rev}&gen={gen}\"",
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
        lines.push(format!(
            "#EXT-X-STREAM-INF:BANDWIDTH=6000000,AUDIO=\"audio\"{res}"
        ));
    }
    lines.push(format!("/hls/video/index.m3u8?rev={rev}&gen={gen}"));

    lines.join("\n") + "\n"
}

pub fn parse_playlist_duration(playlist_text: &str) -> f64 {
    playlist_text
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("#EXTINF:")?;
            let num = rest.split(',').next()?.trim();
            num.parse::<f64>().ok()
        })
        .sum()
}

pub fn needs_hls_restart(target_sec: f64, start_offset: f64, generated_duration: f64) -> bool {
    if target_sec < start_offset - 0.5 {
        return true;
    }
    target_sec > start_offset + generated_duration + 8.0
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
                "p2",
                "-tune",
                "ll",
                "-rc",
                "vbr",
                "-cq",
                "25",
                "-b:v",
                "4500k",
                "-maxrate",
                "6500k",
                "-bufsize",
                "12000k",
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
                "24",
                "-maxrate",
                "6500k",
                "-bufsize",
                "12000k",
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

pub(crate) async fn detect_h264_encoder(ffmpeg_path: &str) -> &'static str {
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
    let mut cmd = Command::new(ffmpeg_path);
    hide_console(&mut cmd);
    let fut = cmd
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
    offset_sec: f64,
) -> Result<(), AppError> {
    std::fs::create_dir_all(audio_dir)?;
    let playlist = audio_dir.join("index.m3u8");
    let seg_pattern = audio_dir.join("seg_%05d.ts");

    let mut cmd = Command::new(ffmpeg_path);
    hide_console(&mut cmd);
    cmd.arg("-y");
    if offset_sec > 0.5 {
        cmd.args(["-ss", &format!("{offset_sec:.3}")]);
    }
    cmd.arg("-i").arg(source_path).args([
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
    ]);
    if offset_sec > 0.5 {
        cmd.args(["-avoid_negative_ts", "make_zero"]);
    }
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

    let child = cmd.spawn().map_err(|err| {
        AppError::Internal(format!("failed to spawn ffmpeg audio {track_idx}: {err}"))
    })?;

    processes
        .register(format!("hls-audio-{track_idx}"), child)
        .await;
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
            hls_start_offset: 0.0,
            hls_generation: 2,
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
        assert!(m3u8.contains("/hls/audio/0/index.m3u8?rev=3&gen=2"));
        assert!(m3u8.contains("/hls/audio/1/index.m3u8?rev=3&gen=2"));
        assert!(m3u8.contains("/hls/video/index.m3u8?rev=3&gen=2"));
    }

    #[test]
    fn parses_playlist_duration_and_restart_window() {
        let pl = "#EXTM3U\n#EXTINF:4.000000,\nseg_00000.ts\n#EXTINF:6.5,\nseg_00001.ts\n";
        assert!((parse_playlist_duration(pl) - 10.5).abs() < 1e-6);

        assert!(!needs_hls_restart(120.0, 100.0, 30.0));
        assert!(needs_hls_restart(90.0, 100.0, 30.0));
        assert!(needs_hls_restart(200.0, 100.0, 30.0));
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

    #[tokio::test]
    async fn injects_media_session_lazy_state() {
        let mgr = MediaSessionManager::new();
        assert!(!mgr.is_hls_started().await);
        assert!(mgr.source_path().await.is_err());
    }
}

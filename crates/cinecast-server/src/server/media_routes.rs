use std::{io::SeekFrom, path::PathBuf};

use axum::{
    body::Body,
    extract::{Multipart, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;

use crate::{
    error::AppError,
    media::{
        hls::HlsStateInfo,
        probe::{MediaInfo, SubtitleTrackInfo},
        screen::{ScreenStartOptions, ScreenStreamStatus},
    },
    server::auth::{is_authorized_request, require_host_header},
    state::AppState,
};

const STREAM_CHUNK_BYTES: usize = 64 * 1024;

pub async fn get_media_info(State(state): State<AppState>) -> Json<Option<MediaInfo>> {
    Json(state.media.get_info().await)
}

#[derive(Debug, Deserialize)]
pub struct LoadMediaRequest {
    pub path: String,
}

pub async fn load_media(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<LoadMediaRequest>,
) -> Result<Json<MediaInfo>, AppError> {
    require_host_header(&state.config, &headers)?;

    let ffprobe = state
        .config
        .binaries
        .ffprobe
        .as_deref()
        .ok_or_else(|| AppError::BinaryMissing("ffprobe not found on PATH".into()))?;

    let current_rev = state.room.snapshot().await.media_revision;
    let next_rev = current_rev.saturating_add(1);

    let info = state
        .media
        .load_file(
            ffprobe,
            &state.config.temp_dir,
            &state.processes,
            PathBuf::from(payload.path),
            next_rev,
        )
        .await?;

    state.room.set_media_loaded(info.file_name.clone()).await;
    Ok(Json(info))
}

#[derive(Debug, Deserialize, Default)]
pub struct StreamQuery {
    pub key: Option<String>,
    pub token: Option<String>,
}

/// Direct HTTP Range streaming (`206 Partial Content`) of the active local media file.
/// Used by native desktop `mpv` clients for instant zero-transcode playback and seeking.
pub async fn stream_media(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<StreamQuery>,
) -> Result<Response, AppError> {
    let auth_key = query.key.as_deref().or(query.token.as_deref());
    if is_authorized_request(&state, &headers, auth_key)
        .await
        .is_none()
    {
        return Err(AppError::Unauthorized(
            "valid room key, session token, or host token required".into(),
        ));
    }

    let path = state.media.source_path().await?;
    let meta = tokio::fs::metadata(&path)
        .await
        .map_err(|err| AppError::NotFound(format!("unable to open media file: {err}")))?;
    let file_size = meta.len();
    let content_type = content_type_for_path(&path);

    if let Some(range_raw) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        let Some((start, end)) = parse_byte_range(range_raw, file_size) else {
            return Ok((
                StatusCode::RANGE_NOT_SATISFIABLE,
                [
                    (header::ACCEPT_RANGES, "bytes".to_string()),
                    (header::CONTENT_RANGE, format!("bytes */{file_size}")),
                ],
                Body::empty(),
            )
                .into_response());
        };

        let len = end.saturating_sub(start).saturating_add(1);
        let body = stream_file_range_body(path, start, len);

        return Ok((
            StatusCode::PARTIAL_CONTENT,
            [
                (header::CONTENT_TYPE, content_type.to_string()),
                (header::ACCEPT_RANGES, "bytes".to_string()),
                (
                    header::CONTENT_RANGE,
                    format!("bytes {start}-{end}/{file_size}"),
                ),
                (header::CONTENT_LENGTH, len.to_string()),
                (header::CACHE_CONTROL, "no-store".to_string()),
            ],
            body,
        )
            .into_response());
    }

    let body = stream_file_range_body(path, 0, file_size);
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type.to_string()),
            (header::ACCEPT_RANGES, "bytes".to_string()),
            (header::CONTENT_LENGTH, file_size.to_string()),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        body,
    )
        .into_response())
}

/// Streams a byte range from a local file using a plain synchronous `std::fs::File`
/// on Tokio's blocking pool with bounded channel backpressure.
/// Avoids Windows `FILE_FLAG_OVERLAPPED` / `ERROR_IO_PENDING` aborts inside `std`
/// (`0xc0000409` `Handle::synchronous_read`) when disks spike under heavy load.
pub(crate) fn stream_file_range_body(path: PathBuf, start: u64, total_len: u64) -> Body {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<axum::body::Bytes, std::io::Error>>(4);

    tokio::task::spawn_blocking(move || {
        use std::io::{Read, Seek};
        let mut file = match std::fs::File::open(&path) {
            Ok(f) => f,
            Err(err) => {
                let _ = tx.blocking_send(Err(err));
                return;
            }
        };
        if start > 0 {
            if let Err(err) = file.seek(SeekFrom::Start(start)) {
                let _ = tx.blocking_send(Err(err));
                return;
            }
        }
        let mut remaining = total_len;
        let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
        while remaining > 0 {
            let to_read = (remaining as usize).min(buf.len());
            match file.read(&mut buf[..to_read]) {
                Ok(0) => break,
                Ok(n) => {
                    remaining = remaining.saturating_sub(n as u64);
                    if tx
                        .blocking_send(Ok(axum::body::Bytes::copy_from_slice(&buf[..n])))
                        .is_err()
                    {
                        break;
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => {
                    let _ = tx.blocking_send(Err(err));
                    break;
                }
            }
        }
    });

    Body::from_stream(futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    }))
}

#[derive(Debug, Deserialize, Default)]
pub struct HlsMasterQuery {
    pub start: Option<f64>,
}

pub async fn hls_master(
    State(state): State<AppState>,
    Query(query): Query<HlsMasterQuery>,
) -> Result<Response, AppError> {
    let ffmpeg = state
        .config
        .binaries
        .ffmpeg
        .as_deref()
        .ok_or_else(|| AppError::BinaryMissing("ffmpeg not found on PATH".into()))?;

    state
        .media
        .ensure_hls_started(ffmpeg, &state.processes, query.start)
        .await?;
    let playlist = state.media.master_playlist().await?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/vnd.apple.mpegurl"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        playlist,
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
pub struct HlsSeekRequest {
    pub time: f64,
}

pub async fn hls_seek(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<StreamQuery>,
    Json(payload): Json<HlsSeekRequest>,
) -> Result<Json<HlsStateInfo>, AppError> {
    let auth_key = query.key.as_deref().or(query.token.as_deref());
    if is_authorized_request(&state, &headers, auth_key)
        .await
        .is_none()
    {
        return Err(AppError::Unauthorized(
            "valid room key, session token, or host token required".into(),
        ));
    }

    let ffmpeg = state
        .config
        .binaries
        .ffmpeg
        .as_deref()
        .ok_or_else(|| AppError::BinaryMissing("ffmpeg not found on PATH".into()))?;

    let info = state
        .media
        .restart_hls_at(ffmpeg, &state.processes, payload.time)
        .await?;
    Ok(Json(info))
}

pub async fn hls_video_file(
    State(state): State<AppState>,
    Path(file): Path<String>,
) -> Result<Response, AppError> {
    let ffmpeg = state
        .config
        .binaries
        .ffmpeg
        .as_deref()
        .ok_or_else(|| AppError::BinaryMissing("ffmpeg not found on PATH".into()))?;

    state
        .media
        .ensure_hls_started(ffmpeg, &state.processes, None)
        .await?;
    let path = state.media.video_segment_path(&file).await?;
    serve_file_with_mime(path, &file).await
}

pub async fn hls_audio_file(
    State(state): State<AppState>,
    Path((track, file)): Path<(usize, String)>,
) -> Result<Response, AppError> {
    let ffmpeg = state
        .config
        .binaries
        .ffmpeg
        .as_deref()
        .ok_or_else(|| AppError::BinaryMissing("ffmpeg not found on PATH".into()))?;

    let path = state
        .media
        .ensure_and_get_audio_path(ffmpeg, &state.processes, track, &file)
        .await?;
    serve_file_with_mime(path, &file).await
}

pub async fn screen_status(State(state): State<AppState>) -> Json<ScreenStreamStatus> {
    Json(state.screen.status().await)
}

pub async fn screen_start(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Option<Json<ScreenStartOptions>>,
) -> Result<Json<ScreenStreamStatus>, AppError> {
    require_host_header(&state.config, &headers)?;
    let ffmpeg = state
        .config
        .binaries
        .ffmpeg
        .as_deref()
        .ok_or_else(|| AppError::BinaryMissing("ffmpeg not found on PATH".into()))?;
    let opts = payload.map(|Json(v)| v).unwrap_or(ScreenStartOptions {
        height: 1080,
        fps: 60,
        bitrate_mbps: 6,
        source: "desktop".to_string(),
    });
    let status = state.screen.start(ffmpeg, &state.processes, opts).await?;
    Ok(Json(status))
}

pub async fn screen_stop(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ScreenStreamStatus>, AppError> {
    require_host_header(&state.config, &headers)?;
    Ok(Json(state.screen.stop(&state.processes).await))
}

/// Zero-SSD live MPEG-TS byte stream from `ffmpeg stdout -> broadcast channel`.
/// Skips lagged chunks so latency stays ~0.3–0.6s even over Cloudflare Tunnel.
pub async fn screen_stream_ts(State(state): State<AppState>) -> Result<Response, AppError> {
    let rx = state.screen.subscribe().await?;
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(chunk) => return Some((Ok::<axum::body::Bytes, std::io::Error>(chunk), rx)),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
            }
        }
    });

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "video/mp2t".to_string()),
            (header::CACHE_CONTROL, "no-store, no-cache".to_string()),
            (
                header::HeaderName::from_static("x-accel-buffering"),
                "no".to_string(),
            ),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}

pub async fn embedded_subtitle(
    State(state): State<AppState>,
    Path(track): Path<usize>,
) -> Result<Response, AppError> {
    let ffmpeg = state
        .config
        .binaries
        .ffmpeg
        .as_deref()
        .ok_or_else(|| AppError::BinaryMissing("ffmpeg not found on PATH".into()))?;

    let path = state.media.embedded_subtitle_path(ffmpeg, track).await?;
    let bytes = tokio::fs::read(path).await?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/vtt; charset=utf-8")],
        bytes,
    )
        .into_response())
}

pub async fn upload_subtitle(
    State(state): State<AppState>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Result<Json<SubtitleTrackInfo>, AppError> {
    require_host_header(&state.config, &headers)?;
    let mut file_name = "subtitle.srt".to_string();
    let mut content: Option<String> = None;

    if let Some(field) = multipart
        .next_field()
        .await
        .map_err(|err| AppError::BadRequest(err.to_string()))?
    {
        if let Some(name) = field.file_name() {
            file_name = name.to_string();
        }
        let bytes = field
            .bytes()
            .await
            .map_err(|err| AppError::BadRequest(err.to_string()))?;
        content = Some(String::from_utf8_lossy(&bytes).into_owned());
    }

    let raw = content.ok_or_else(|| AppError::BadRequest("missing subtitle file".into()))?;
    let is_vtt = file_name.to_lowercase().ends_with(".vtt");
    let title = std::path::Path::new(&file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or(file_name);

    let track = state
        .media
        .add_external_subtitle(title, &raw, is_vtt)
        .await?;
    Ok(Json(track))
}

pub async fn external_subtitle(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let path = state.media.external_subtitle_path(&id).await?;
    let bytes = tokio::fs::read(path).await?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/vtt; charset=utf-8")],
        bytes,
    )
        .into_response())
}

pub fn parse_byte_range(header_val: &str, file_size: u64) -> Option<(u64, u64)> {
    if file_size == 0 {
        return None;
    }
    let spec = header_val.trim().strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None;
    }
    let (start_s, end_s) = spec.split_once('-')?;
    let start_s = start_s.trim();
    let end_s = end_s.trim();

    if start_s.is_empty() {
        let suffix: u64 = end_s.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = file_size.saturating_sub(suffix);
        return Some((start, file_size - 1));
    }

    let start: u64 = start_s.parse().ok()?;
    if start >= file_size {
        return None;
    }

    let end = if end_s.is_empty() {
        file_size - 1
    } else {
        end_s.parse::<u64>().ok()?.min(file_size - 1)
    };

    if end < start {
        return None;
    }
    Some((start, end))
}

fn content_type_for_path(path: &std::path::Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "mkv" => "video/x-matroska",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "avi" => "video/x-msvideo",
        "ts" => "video/mp2t",
        _ => "application/octet-stream",
    }
}

async fn serve_file_with_mime(path: PathBuf, file_name: &str) -> Result<Response, AppError> {
    let meta = tokio::fs::metadata(&path)
        .await
        .map_err(|_| AppError::NotFound(format!("segment not ready: {file_name}")))?;
    let len = meta.len();
    let body = stream_file_range_body(path, 0, len);

    let content_type = if file_name.ends_with(".m3u8") {
        "application/vnd.apple.mpegurl"
    } else if file_name.ends_with(".ts") {
        "video/mp2t"
    } else if file_name.ends_with(".vtt") {
        "text/vtt; charset=utf-8"
    } else {
        "application/octet-stream"
    };

    let cache = if file_name.ends_with(".m3u8") {
        "no-store"
    } else {
        "public, max-age=3600"
    };

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type.to_string()),
            (header::CONTENT_LENGTH, len.to_string()),
            (header::CACHE_CONTROL, cache.to_string()),
        ],
        body,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::ServerConfig, server::build_router};
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;
    use uuid::Uuid;

    #[test]
    fn parses_byte_ranges_correctly() {
        assert_eq!(parse_byte_range("bytes=0-9", 100), Some((0, 9)));
        assert_eq!(parse_byte_range("bytes=50-", 100), Some((50, 99)));
        assert_eq!(parse_byte_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_byte_range("bytes=80-999", 100), Some((80, 99)));
        assert!(parse_byte_range("bytes=100-120", 100).is_none());
        assert!(parse_byte_range("bytes=20-10", 100).is_none());
        assert!(parse_byte_range("bytes=-0", 100).is_none());
        assert!(parse_byte_range("items=0-5", 100).is_none());
    }

    #[tokio::test]
    async fn stream_endpoint_supports_auth_200_206_and_416() {
        let dir = std::env::temp_dir().join(format!("cinecast-range-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let file = dir.join("sample.mp4");
        let payload: Vec<u8> = (0u8..100).collect();
        std::fs::write(&file, &payload).expect("write sample file");

        // Write a tiny stub media session directly using load_file if ffprobe is present,
        // otherwise test 401 and 404 auth/empty checks cleanly.
        let cfg = ServerConfig::new_default();
        let room_key = cfg.room_key.clone();
        let state = AppState::new(cfg, dir.clone());
        let app = build_router(state.clone());

        // Unauthorized -> 401
        let unauth_req = Request::builder()
            .uri("/api/media/stream")
            .body(Body::empty())
            .expect("build req");
        let unauth_resp = app.clone().oneshot(unauth_req).await.expect("call router");
        assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

        // Authorized with no loaded media -> 404
        let missing_req = Request::builder()
            .uri(format!("/api/media/stream?key={room_key}"))
            .body(Body::empty())
            .expect("build req");
        let missing_resp = app.clone().oneshot(missing_req).await.expect("call router");
        assert_eq!(missing_resp.status(), StatusCode::NOT_FOUND);

        // If ffprobe is installed locally, verify real 200, 206, and 416 responses using a valid mp4
        // generated by ffmpeg when available, or skip gracefully on minimal CI runners.
        if let (Some(ffprobe), Some(ffmpeg)) = (
            state.config.binaries.ffprobe.as_deref(),
            state.config.binaries.ffmpeg.as_deref(),
        ) {
            let valid_mp4 = dir.join("tiny.mp4");
            let status = std::process::Command::new(ffmpeg)
                .args([
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=black:s=64x64:d=0.2:r=10",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .arg(&valid_mp4)
                .output();
            if status.is_ok_and(|o| o.status.success()) {
                let raw_bytes = std::fs::read(&valid_mp4).expect("read tiny mp4");
                state
                    .media
                    .load_file(ffprobe, &dir, &state.processes, valid_mp4, 1)
                    .await
                    .expect("load tiny mp4");
                assert!(!state.media.is_hls_started().await);

                let full_req = Request::builder()
                    .uri(format!("/api/media/stream?key={room_key}"))
                    .body(Body::empty())
                    .expect("build req");
                let full_resp = app.clone().oneshot(full_req).await.expect("call router");
                assert_eq!(full_resp.status(), StatusCode::OK);
                assert_eq!(
                    full_resp.headers().get(header::ACCEPT_RANGES).unwrap(),
                    "bytes"
                );
                assert_eq!(
                    full_resp.headers().get(header::CONTENT_TYPE).unwrap(),
                    "video/mp4"
                );

                let part_req = Request::builder()
                    .uri(format!("/api/media/stream?key={room_key}"))
                    .header(header::RANGE, "bytes=10-25")
                    .body(Body::empty())
                    .expect("build req");
                let part_resp = app.clone().oneshot(part_req).await.expect("call router");
                assert_eq!(part_resp.status(), StatusCode::PARTIAL_CONTENT);
                assert_eq!(
                    part_resp.headers().get(header::CONTENT_RANGE).unwrap(),
                    &format!("bytes 10-25/{}", raw_bytes.len())
                );
                let body = part_resp
                    .into_body()
                    .collect()
                    .await
                    .expect("read body")
                    .to_bytes();
                assert_eq!(&body[..], &raw_bytes[10..=25]);

                let bad_req = Request::builder()
                    .uri(format!("/api/media/stream?key={room_key}"))
                    .header(header::RANGE, "bytes=99999999-99999999")
                    .body(Body::empty())
                    .expect("build req");
                let bad_resp = app.oneshot(bad_req).await.expect("call router");
                assert_eq!(bad_resp.status(), StatusCode::RANGE_NOT_SATISFIABLE);
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}

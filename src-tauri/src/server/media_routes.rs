use std::path::PathBuf;

use axum::{
    extract::{Multipart, Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;

use crate::{
    error::AppError,
    media::probe::{MediaInfo, SubtitleTrackInfo},
    server::auth::require_host_header,
    state::AppState,
};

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

    let ffmpeg = state
        .config
        .binaries
        .ffmpeg
        .as_deref()
        .ok_or_else(|| AppError::BinaryMissing("ffmpeg not found on PATH".into()))?;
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
            ffmpeg,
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

pub async fn hls_master(State(state): State<AppState>) -> Result<Response, AppError> {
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

pub async fn hls_video_file(
    State(state): State<AppState>,
    Path(file): Path<String>,
) -> Result<Response, AppError> {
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

    let path =
        state.media.ensure_and_get_audio_path(ffmpeg, &state.processes, track, &file).await?;
    serve_file_with_mime(path, &file).await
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
    Ok((StatusCode::OK, [(header::CONTENT_TYPE, "text/vtt; charset=utf-8")], bytes).into_response())
}

pub async fn upload_subtitle(
    State(state): State<AppState>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Result<Json<SubtitleTrackInfo>, AppError> {
    require_host_header(&state.config, &headers)?;
    let mut file_name = "subtitle.srt".to_string();
    let mut content: Option<String> = None;

    if let Some(field) =
        multipart.next_field().await.map_err(|err| AppError::BadRequest(err.to_string()))?
    {
        if let Some(name) = field.file_name() {
            file_name = name.to_string();
        }
        let bytes = field.bytes().await.map_err(|err| AppError::BadRequest(err.to_string()))?;
        content = Some(String::from_utf8_lossy(&bytes).into_owned());
    }

    let raw = content.ok_or_else(|| AppError::BadRequest("missing subtitle file".into()))?;
    let is_vtt = file_name.to_lowercase().ends_with(".vtt");
    let title = std::path::Path::new(&file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or(file_name);

    let track = state.media.add_external_subtitle(title, &raw, is_vtt).await?;
    Ok(Json(track))
}

pub async fn external_subtitle(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let path = state.media.external_subtitle_path(&id).await?;
    let bytes = tokio::fs::read(path).await?;
    Ok((StatusCode::OK, [(header::CONTENT_TYPE, "text/vtt; charset=utf-8")], bytes).into_response())
}

async fn serve_file_with_mime(path: PathBuf, file_name: &str) -> Result<Response, AppError> {
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| AppError::NotFound(format!("segment not ready: {file_name}")))?;

    let content_type = if file_name.ends_with(".m3u8") {
        "application/vnd.apple.mpegurl"
    } else if file_name.ends_with(".ts") {
        "video/mp2t"
    } else if file_name.ends_with(".vtt") {
        "text/vtt; charset=utf-8"
    } else {
        "application/octet-stream"
    };

    let cache = if file_name.ends_with(".m3u8") { "no-store" } else { "public, max-age=3600" };

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, content_type), (header::CACHE_CONTROL, cache)],
        bytes,
    )
        .into_response())
}

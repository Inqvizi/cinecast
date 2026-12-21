pub mod auth;
pub mod media_routes;
pub mod room;
pub mod ws;

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use rust_embed::Embed;
use serde::Serialize;
use tokio::fs::File;
use tokio_util::io::ReaderStream;
use tower_http::{
    cors::{Any, CorsLayer},
    trace::TraceLayer,
};

#[derive(Embed)]
#[folder = "../../dist"]
struct EmbeddedWebAssets;

async fn embedded_static_handler(uri: Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    let lookup = if raw_path.is_empty() {
        "index.html"
    } else {
        raw_path
    };

    if let Some(asset) = EmbeddedWebAssets::get(lookup) {
        let mime = mime_guess::from_path(lookup).first_or_octet_stream();
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, mime.as_ref().to_string())],
            asset.data.into_owned(),
        )
            .into_response();
    }

    if let Some(index) = EmbeddedWebAssets::get("index.html") {
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8".to_string())],
            index.data.into_owned(),
        )
            .into_response();
    }

    (StatusCode::NOT_FOUND, "web UI not embedded").into_response()
}

use crate::{
    config::{resolve_desktop_installer, BinaryAvailability},
    error::AppError,
    server::auth::require_host_header,
    state::AppState,
    tunnel::TunnelStatus,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub status: &'static str,
    pub version: &'static str,
    pub port: u16,
    pub binaries: BinaryAvailability,
    pub desktop_installer_available: bool,
}

async fn health_handler(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        port: state.port(),
        binaries: state.config.binaries.clone(),
        desktop_installer_available: resolve_desktop_installer().is_some(),
    })
}

async fn download_desktop_handler() -> Result<Response, AppError> {
    let path = resolve_desktop_installer()
        .ok_or_else(|| AppError::NotFound("desktop installer not built yet".into()))?;
    stream_installer_file(&path).await
}

async fn stream_installer_file(path: &std::path::Path) -> Result<Response, AppError> {
    let file = File::open(path)
        .await
        .map_err(|err| AppError::NotFound(format!("unable to open desktop installer: {err}")))?;
    let len = file.metadata().await?.len();
    let stream = ReaderStream::with_capacity(file, 64 * 1024);

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"CineCast-Setup.exe\"".to_string(),
            ),
            (header::CONTENT_LENGTH, len.to_string()),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}

async fn tunnel_status_handler(State(state): State<AppState>) -> Json<TunnelStatus> {
    Json(state.tunnel.status().await)
}

async fn tunnel_start_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<TunnelStatus>, AppError> {
    require_host_header(&state.config, &headers)?;
    let cf = state
        .config
        .binaries
        .cloudflared
        .as_deref()
        .ok_or_else(|| AppError::BinaryMissing("cloudflared not found on PATH".into()))?;
    let status = state
        .tunnel
        .start(cf, state.port(), &state.processes)
        .await?;
    Ok(Json(status))
}

async fn tunnel_stop_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<TunnelStatus>, AppError> {
    require_host_header(&state.config, &headers)?;
    Ok(Json(state.tunnel.stop(&state.processes).await))
}

pub fn build_router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/api/health", get(health_handler))
        .route("/api/download/desktop", get(download_desktop_handler))
        .route("/api/auth/verify", post(auth::verify_handler))
        .route("/api/media/info", get(media_routes::get_media_info))
        .route("/api/media/load", post(media_routes::load_media))
        .route("/api/media/stream", get(media_routes::stream_media))
        .route("/hls/master.m3u8", get(media_routes::hls_master))
        .route("/hls/seek", post(media_routes::hls_seek))
        .route("/hls/video/{file}", get(media_routes::hls_video_file))
        .route(
            "/hls/audio/{track}/{file}",
            get(media_routes::hls_audio_file),
        )
        .route("/api/screen/status", get(media_routes::screen_status))
        .route("/api/screen/start", post(media_routes::screen_start))
        .route("/api/screen/stop", post(media_routes::screen_stop))
        .route("/api/screen/stream.ts", get(media_routes::screen_stream_ts))
        .route(
            "/api/subtitles/embedded/{track}",
            get(media_routes::embedded_subtitle),
        )
        .route("/api/subtitles/upload", post(media_routes::upload_subtitle))
        .route(
            "/api/subtitles/external/{id}",
            get(media_routes::external_subtitle),
        )
        .route("/api/tunnel/status", get(tunnel_status_handler))
        .route("/api/tunnel/start", post(tunnel_start_handler))
        .route("/api/tunnel/stop", post(tunnel_stop_handler))
        .route("/ws", get(ws::ws_handler))
        .fallback(embedded_static_handler)
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ServerConfig;
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_endpoint_returns_ok_and_port() {
        let state = AppState::new(ServerConfig::new_default(), std::env::temp_dir());
        state.set_bound_port(41234);

        let app = build_router(state);
        let req = Request::builder()
            .uri("/api/health")
            .body(Body::empty())
            .expect("build req");

        let response = app.oneshot(req).await.expect("call router");
        assert_eq!(response.status(), StatusCode::OK);

        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("read body")
            .to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).expect("parse json");

        assert_eq!(json["status"], "ok");
        assert_eq!(json["port"], 41234);
        assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
    }

    #[tokio::test]
    async fn streams_desktop_installer_with_attachment_header() {
        let dir =
            std::env::temp_dir().join(format!("cinecast-dl-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).expect("create dir");
        let file = dir.join("CineCast-Setup.exe");
        std::fs::write(&file, b"MZfake-installer").expect("write fake exe");

        let resp = stream_installer_file(&file)
            .await
            .expect("stream installer");
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers().get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment; filename=\"CineCast-Setup.exe\""
        );
        let bytes = resp
            .into_body()
            .collect()
            .await
            .expect("read body")
            .to_bytes();
        assert_eq!(&bytes[..], b"MZfake-installer");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

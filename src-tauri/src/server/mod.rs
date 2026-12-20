pub mod auth;
pub mod media_routes;
pub mod room;
pub mod ws;

use axum::{
    extract::State,
    http::HeaderMap,
    routing::{get, post},
    Json, Router,
};
use serde::Serialize;
use tower_http::{
    cors::{Any, CorsLayer},
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

use crate::{
    config::BinaryAvailability, error::AppError, server::auth::require_host_header,
    state::AppState, tunnel::TunnelStatus,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub status: &'static str,
    pub version: &'static str,
    pub port: u16,
    pub binaries: BinaryAvailability,
}

async fn health_handler(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        port: state.port(),
        binaries: state.config.binaries.clone(),
    })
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
    let status = state.tunnel.start(cf, state.port(), &state.processes).await?;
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
    let index_path = state.frontend_dir.join("index.html");
    let static_service =
        ServeDir::new(&state.frontend_dir).not_found_service(ServeFile::new(index_path));

    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any);

    Router::new()
        .route("/api/health", get(health_handler))
        .route("/api/auth/verify", post(auth::verify_handler))
        .route("/api/media/info", get(media_routes::get_media_info))
        .route("/api/media/load", post(media_routes::load_media))
        .route("/api/media/stream", get(media_routes::stream_media))
        .route("/hls/master.m3u8", get(media_routes::hls_master))
        .route("/hls/seek", post(media_routes::hls_seek))
        .route("/hls/video/{file}", get(media_routes::hls_video_file))
        .route("/hls/audio/{track}/{file}", get(media_routes::hls_audio_file))
        .route("/api/subtitles/embedded/{track}", get(media_routes::embedded_subtitle))
        .route("/api/subtitles/upload", post(media_routes::upload_subtitle))
        .route("/api/subtitles/external/{id}", get(media_routes::external_subtitle))
        .route("/api/tunnel/status", get(tunnel_status_handler))
        .route("/api/tunnel/start", post(tunnel_start_handler))
        .route("/api/tunnel/stop", post(tunnel_stop_handler))
        .route("/ws", get(ws::ws_handler))
        .fallback_service(static_service)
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
        let req = Request::builder().uri("/api/health").body(Body::empty()).expect("build req");

        let response = app.oneshot(req).await.expect("call router");
        assert_eq!(response.status(), StatusCode::OK);

        let bytes = response.into_body().collect().await.expect("read body").to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).expect("parse json");

        assert_eq!(json["status"], "ok");
        assert_eq!(json["port"], 41234);
        assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
    }
}

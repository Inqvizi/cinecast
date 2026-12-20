pub mod auth;
pub mod room;
pub mod ws;

use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use serde::Serialize;
use tower_http::{
    cors::{Any, CorsLayer},
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

use crate::{config::BinaryAvailability, state::AppState};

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

pub fn build_router(state: AppState) -> Router {
    let index_path = state.frontend_dir.join("index.html");
    let static_service =
        ServeDir::new(&state.frontend_dir).not_found_service(ServeFile::new(index_path));

    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any);

    Router::new()
        .route("/api/health", get(health_handler))
        .route("/api/auth/verify", post(auth::verify_handler))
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

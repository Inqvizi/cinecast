use std::collections::HashSet;

use axum::{extract::State, http::HeaderMap, Json};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::{config::ServerConfig, error::AppError, state::AppState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthRole {
    Host,
    Viewer,
}

#[derive(Default)]
pub struct SessionStore {
    viewer_tokens: RwLock<HashSet<String>>,
}

impl SessionStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn issue_viewer_token(&self) -> String {
        let token = Uuid::new_v4().simple().to_string();
        let mut guard = self.viewer_tokens.write().await;
        guard.insert(token.clone());
        token
    }

    pub async fn is_valid_viewer_token(&self, token: &str) -> bool {
        let guard = self.viewer_tokens.read().await;
        guard.contains(token)
    }
}

pub fn verify_access(
    config: &ServerConfig,
    key: Option<&str>,
    pin: Option<&str>,
    host_token: Option<&str>,
) -> Result<AuthRole, AppError> {
    if let Some(ht) = host_token {
        if !ht.is_empty() && constant_time_eq(ht.as_bytes(), config.host_token.as_bytes()) {
            return Ok(AuthRole::Host);
        }
    }

    if let Some(k) = key {
        if !k.is_empty() && constant_time_eq(k.as_bytes(), config.room_key.as_bytes()) {
            return Ok(AuthRole::Viewer);
        }
    }

    if let Some(p) = pin {
        let trimmed = p.trim();
        if trimmed.len() == 4 && constant_time_eq(trimmed.as_bytes(), config.room_pin.as_bytes()) {
            return Ok(AuthRole::Viewer);
        }
    }

    Err(AppError::Unauthorized(
        "invalid access key, PIN, or host token".into(),
    ))
}

pub async fn is_authorized_request(
    state: &AppState,
    headers: &HeaderMap,
    query_key: Option<&str>,
) -> Option<AuthRole> {
    let host_token = headers.get("x-host-token").and_then(|v| v.to_str().ok());
    if let Some(ht) = host_token {
        if constant_time_eq(ht.as_bytes(), state.config.host_token.as_bytes()) {
            return Some(AuthRole::Host);
        }
    }

    let session_token = headers.get("x-session-token").and_then(|v| v.to_str().ok());
    if let Some(st) = session_token {
        if state.sessions.is_valid_viewer_token(st).await {
            return Some(AuthRole::Viewer);
        }
    }

    if let Some(k) = query_key {
        if !k.is_empty() && constant_time_eq(k.as_bytes(), state.config.host_token.as_bytes()) {
            return Some(AuthRole::Host);
        }
        if !k.is_empty() && constant_time_eq(k.as_bytes(), state.config.room_key.as_bytes()) {
            return Some(AuthRole::Viewer);
        }
        if state.sessions.is_valid_viewer_token(k).await {
            return Some(AuthRole::Viewer);
        }
    }

    None
}

pub fn require_host_header(config: &ServerConfig, headers: &HeaderMap) -> Result<(), AppError> {
    let host_token = headers.get("x-host-token").and_then(|v| v.to_str().ok());
    match verify_access(config, None, None, host_token) {
        Ok(AuthRole::Host) => Ok(()),
        _ => Err(AppError::Forbidden("host token required".into())),
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyRequest {
    pub key: Option<String>,
    pub pin: Option<String>,
    pub host_token: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyResponse {
    pub ok: bool,
    pub role: AuthRole,
    pub session_token: String,
}

pub async fn verify_handler(
    State(state): State<AppState>,
    Json(payload): Json<VerifyRequest>,
) -> Result<Json<VerifyResponse>, AppError> {
    let role = verify_access(
        &state.config,
        payload.key.as_deref(),
        payload.pin.as_deref(),
        payload.host_token.as_deref(),
    )?;

    let session_token = match role {
        AuthRole::Host => state.config.host_token.clone(),
        AuthRole::Viewer => state.sessions.issue_viewer_token().await,
    };

    Ok(Json(VerifyResponse {
        ok: true,
        role,
        session_token,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_host_key_and_pin() {
        let cfg = ServerConfig::new_default();
        assert_eq!(
            verify_access(&cfg, None, None, Some(&cfg.host_token)).unwrap(),
            AuthRole::Host
        );
        assert_eq!(
            verify_access(&cfg, Some(&cfg.room_key), None, None).unwrap(),
            AuthRole::Viewer
        );
        assert_eq!(
            verify_access(&cfg, None, Some(&cfg.room_pin), None).unwrap(),
            AuthRole::Viewer
        );
        assert!(verify_access(&cfg, Some("wrong"), Some("9999"), Some("bad")).is_err());
    }
}

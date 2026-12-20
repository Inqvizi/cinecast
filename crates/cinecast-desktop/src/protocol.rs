use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackAction {
    Play,
    Pause,
    Seek,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomState {
    #[serde(default)]
    pub is_playing: bool,
    #[serde(default)]
    pub media_time: f64,
    #[serde(default)]
    pub server_timestamp_ms: u64,
    #[serde(default)]
    pub media_revision: u64,
    #[serde(default)]
    pub media_title: Option<String>,
}

impl RoomState {
    pub fn projected_time_now(&self) -> f64 {
        if !self.is_playing || self.server_timestamp_ms == 0 {
            return self.media_time.max(0.0);
        }
        let elapsed = now_ms().saturating_sub(self.server_timestamp_ms) as f64 / 1000.0;
        (self.media_time + elapsed).max(0.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedRoomUrl {
    pub base_url: String,
    pub key: Option<String>,
}

impl ParsedRoomUrl {
    pub fn ws_url(&self) -> String {
        let ws_base = if let Some(rest) = self.base_url.strip_prefix("https://") {
            format!("wss://{rest}")
        } else if let Some(rest) = self.base_url.strip_prefix("http://") {
            format!("ws://{rest}")
        } else {
            format!("ws://{}", self.base_url)
        };
        format!("{ws_base}/ws")
    }
}

pub fn parse_room_url(raw: &str) -> Option<ParsedRoomUrl> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };

    let (without_query, query) = match with_scheme.split_once('?') {
        Some((a, b)) => (a, Some(b)),
        None => (with_scheme.as_str(), None),
    };

    let base_url = without_query.trim_end_matches('/').to_string();
    let key = query.and_then(|q| {
        q.split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            if k == "key" && !v.is_empty() {
                Some(v.to_string())
            } else {
                None
            }
        })
    });

    Some(ParsedRoomUrl { base_url, key })
}

pub fn format_timecode(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "00:00".to_string();
    }
    let total = seconds.floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_and_tunnel_room_urls() {
        let lan = parse_room_url("http://127.0.0.1:38420/?key=abc123").expect("parse lan");
        assert_eq!(lan.base_url, "http://127.0.0.1:38420");
        assert_eq!(lan.key.as_deref(), Some("abc123"));
        assert_eq!(lan.ws_url(), "ws://127.0.0.1:38420/ws");

        let tunnel = parse_room_url("demo.trycloudflare.com/").expect("parse tunnel");
        assert_eq!(tunnel.base_url, "https://demo.trycloudflare.com");
        assert_eq!(tunnel.key, None);
        assert_eq!(tunnel.ws_url(), "wss://demo.trycloudflare.com/ws");
    }

    #[test]
    fn formats_timecodes() {
        assert_eq!(format_timecode(65.0), "01:05");
        assert_eq!(format_timecode(3661.0), "1:01:01");
    }
}

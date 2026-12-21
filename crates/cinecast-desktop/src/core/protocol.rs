use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RoomMode {
    #[default]
    Cinema,
    Screen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AuthRole {
    Host,
    #[default]
    Viewer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SyncStatus {
    #[default]
    Synced,
    SoftSync,
    Buffering,
    Drift,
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
#[allow(dead_code)]
pub struct Participant {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub role: AuthRole,
    #[serde(default)]
    pub ping_ms: Option<u32>,
    #[serde(default)]
    pub drift_ms: Option<i32>,
    #[serde(default)]
    pub sync_status: SyncStatus,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct RoomState {
    #[serde(default)]
    pub mode: RoomMode,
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
    #[serde(default)]
    pub host_only_control: bool,
    #[serde(default)]
    pub screen_share_active: bool,
    #[serde(default)]
    pub screen_host_peer_id: Option<String>,
}

impl RoomState {
    /// Projects the authoritative room playback position adjusted by an NTP clock offset.
    pub fn projected_time_with_offset(&self, clock_offset_ms: i64) -> f64 {
        if !self.is_playing || self.server_timestamp_ms == 0 {
            return self.media_time.max(0.0);
        }
        let server_now_ms = (now_ms() as i64).saturating_add(clock_offset_ms);
        let elapsed_ms = server_now_ms.saturating_sub(self.server_timestamp_ms as i64);
        let elapsed = (elapsed_ms.max(0) as f64) / 1000.0;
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

    pub fn invite_url(&self) -> String {
        match &self.key {
            Some(k) => format!("{}/?key={k}", self.base_url),
            None => self.base_url.clone(),
        }
    }
}

pub fn parse_room_url(raw: &str) -> Option<ParsedRoomUrl> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if trimmed.starts_with("127.0.0.1")
        || trimmed.starts_with("localhost")
        || trimmed.starts_with("192.168.")
        || trimmed.starts_with("10.")
    {
        format!("http://{trimmed}")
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

/// Parses `HH:MM:SS`, `MM:SS`, or raw seconds (`90` / `90.5`).
#[allow(dead_code)]
pub fn parse_timestamp_input(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    match parts.len() {
        1 => {
            let s: f64 = parts[0].parse().ok()?;
            if s.is_finite() && s >= 0.0 {
                Some(s)
            } else {
                None
            }
        }
        2 => {
            let m: u64 = parts[0].parse().ok()?;
            let s: f64 = parts[1].parse().ok()?;
            if s.is_finite() && (0.0..60.0).contains(&s) {
                Some((m * 60) as f64 + s)
            } else {
                None
            }
        }
        3 => {
            let h: u64 = parts[0].parse().ok()?;
            let m: u64 = parts[1].parse().ok()?;
            let s: f64 = parts[2].parse().ok()?;
            if m < 60 && s.is_finite() && (0.0..60.0).contains(&s) {
                Some((h * 3600 + m * 60) as f64 + s)
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_lan_and_tunnel_room_urls() {
        let lan = parse_room_url("http://127.0.0.1:38420/?key=abc123").expect("parse lan");
        assert_eq!(lan.base_url, "http://127.0.0.1:38420");
        assert_eq!(lan.key.as_deref(), Some("abc123"));
        assert_eq!(lan.ws_url(), "ws://127.0.0.1:38420/ws");
        assert_eq!(lan.invite_url(), "http://127.0.0.1:38420/?key=abc123");

        let bare_lan = parse_room_url("192.168.1.50:38420").expect("parse bare lan");
        assert_eq!(bare_lan.base_url, "http://192.168.1.50:38420");

        let tunnel = parse_room_url("demo.trycloudflare.com/").expect("parse tunnel");
        assert_eq!(tunnel.base_url, "https://demo.trycloudflare.com");
        assert_eq!(tunnel.key, None);
        assert_eq!(tunnel.ws_url(), "wss://demo.trycloudflare.com/ws");
    }

    #[test]
    fn formats_timecodes_cleanly() {
        assert_eq!(format_timecode(-5.0), "00:00");
        assert_eq!(format_timecode(65.0), "01:05");
        assert_eq!(format_timecode(3661.0), "1:01:01");
    }

    #[test]
    fn parses_jump_timestamps() {
        assert_eq!(parse_timestamp_input("90"), Some(90.0));
        assert_eq!(parse_timestamp_input("12:30"), Some(750.0));
        assert_eq!(parse_timestamp_input("1:45:00"), Some(6300.0));
        assert_eq!(parse_timestamp_input("bad"), None);
        assert_eq!(parse_timestamp_input("1:75:00"), None);
    }
}

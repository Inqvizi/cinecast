use std::{fs, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::i18n::Lang;

const MAX_RECENT_ROOMS: usize = 6;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecentRoom {
    pub url: String,
    pub label: String,
    pub last_used_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopConfig {
    pub lang: Lang,
    pub display_name: String,
    pub volume: f32,
    pub muted: bool,
    pub sidebar_open: bool,
    pub hwdec_enabled: bool,
    pub sub_scale: f64,
    pub sub_offset: f64,
    pub auto_resume: bool,
    pub mpv_override_path: Option<String>,
    pub last_seen_version: String,
    pub recent_rooms: Vec<RecentRoom>,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            lang: Lang::detect(),
            display_name: "Desktop".to_string(),
            volume: 80.0,
            muted: false,
            sidebar_open: true,
            hwdec_enabled: true,
            sub_scale: 1.0,
            sub_offset: 0.0,
            auto_resume: true,
            mpv_override_path: None,
            last_seen_version: String::new(),
            recent_rooms: Vec::new(),
        }
    }
}

impl DesktopConfig {
    pub fn config_path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("CineCast").join("desktop-state.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn push_recent_room(&mut self, url: String, label: String, unix_secs: u64) {
        let trimmed = url.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        self.recent_rooms.retain(|r| r.url != trimmed);
        self.recent_rooms.insert(
            0,
            RecentRoom {
                url: trimmed,
                label,
                last_used_unix: unix_secs,
            },
        );
        self.recent_rooms.truncate(MAX_RECENT_ROOMS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_rooms_dedup_and_cap() {
        let mut cfg = DesktopConfig::default();
        for i in 0..10 {
            cfg.push_recent_room(format!("http://host:{i}"), format!("Room {i}"), i);
        }
        assert_eq!(cfg.recent_rooms.len(), MAX_RECENT_ROOMS);
        assert_eq!(cfg.recent_rooms[0].url, "http://host:9");

        cfg.push_recent_room("http://host:7".into(), "Room 7 again".into(), 20);
        assert_eq!(cfg.recent_rooms.len(), MAX_RECENT_ROOMS);
        assert_eq!(cfg.recent_rooms[0].url, "http://host:7");
    }
}

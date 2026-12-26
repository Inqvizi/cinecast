use std::{fs, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::i18n::Lang;
use crate::ui::theme::AccentPreset;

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
    pub accent: AccentPreset,
    pub custom_domain: String,
    pub cache_mb: u32,
    pub relaxed_sync: bool,
    pub autohide_ms: u64,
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
            accent: AccentPreset::Amber,
            custom_domain: String::new(),
            cache_mb: 64,
            relaxed_sync: false,
            autohide_ms: 3000,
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

    pub fn normalized_custom_domain(&self) -> Option<String> {
        let trimmed = self.custom_domain.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            return None;
        }
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            Some(trimmed.to_string())
        } else {
            Some(format!("https://{trimmed}"))
        }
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

    #[test]
    fn deserializes_empty_config_with_defaults() {
        let cfg: DesktopConfig = serde_json::from_str("{}").expect("empty json");
        assert_eq!(cfg.accent, AccentPreset::Amber);
        assert_eq!(cfg.custom_domain, "");
        assert_eq!(cfg.cache_mb, 64);
        assert!(!cfg.relaxed_sync);
        assert_eq!(cfg.autohide_ms, 3000);
    }

    #[test]
    fn normalizes_custom_domain() {
        let mut cfg = DesktopConfig::default();
        assert_eq!(cfg.normalized_custom_domain(), None);

        cfg.custom_domain = "  watch.example.xyz/  ".into();
        assert_eq!(
            cfg.normalized_custom_domain().as_deref(),
            Some("https://watch.example.xyz")
        );

        cfg.custom_domain = "http://local.test:8080/".into();
        assert_eq!(
            cfg.normalized_custom_domain().as_deref(),
            Some("http://local.test:8080")
        );
    }
}

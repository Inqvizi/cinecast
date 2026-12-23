use crate::core::i18n::Lang;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct WhatsNewContent {
    pub version: &'static str,
    pub release_url: &'static str,
    pub title: &'static str,
    pub items: &'static [&'static str],
}

/// Embedded release notes displayed once right after an in-place upgrade.
/// Opens instantaneously offline and automatically matches the active UI language.
pub fn current_whats_new(lang: Lang) -> WhatsNewContent {
    match lang {
        Lang::Uk => WhatsNewContent {
            version: CURRENT_VERSION,
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.13",
            title: "Що нового в CineCast",
            items: &[
                "Усунено петлю перемоток HardSeek: поріг синхронізації 0.5 с / 3.5 с, м'яка корекція 0.97x / 1.03x і пауза 2.5 с після seek.",
                "Плавніше відтворення фільмів: буфер libmpv 128 МБ (readahead 30 с).",
                "Дедуплікація команд set_speed / set_pause / set_volume у libmpv.",
                "Автовизначення Tailscale, Radmin VPN, Hamachi, ZeroTier, WireGuard, LAN і Porthole.",
            ],
        },
        Lang::En => WhatsNewContent {
            version: CURRENT_VERSION,
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.13",
            title: "What's New in CineCast",
            items: &[
                "Eliminated HardSeek keyframe loops: relaxed thresholds (0.5 s / 3.5 s), gentler soft-sync (0.97x / 1.03x), and 2.5 s post-seek cooldown.",
                "Smoother movie playback with 128 MiB libmpv cache buffer (30 s readahead).",
                "Deduplicated set_speed / set_pause / set_volume calls inside libmpv.",
                "Auto-detection for Tailscale, Radmin VPN, Hamachi, ZeroTier, WireGuard, LAN, and Porthole.",
            ],
        },
    }
}

/// Returns `true` only when the user upgraded from an older recorded version.
/// First-time installs (empty `last_seen`) stay quiet.
pub fn should_show_whats_new(last_seen: &str, current: &str) -> bool {
    !last_seen.trim().is_empty() && last_seen.trim() != current.trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whats_new_triggers_only_on_upgrade() {
        assert!(!should_show_whats_new("", "0.2.4"));
        assert!(!should_show_whats_new("0.2.4", "0.2.4"));
        assert!(should_show_whats_new("0.2.3", "0.2.4"));
        assert!(should_show_whats_new("0.2.0", "0.2.4"));
        assert!(!current_whats_new(Lang::Uk).items.is_empty());
        assert!(!current_whats_new(Lang::En).items.is_empty());
    }
}

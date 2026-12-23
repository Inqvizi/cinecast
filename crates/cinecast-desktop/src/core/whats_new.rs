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
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.14",
            title: "Що нового в CineCast",
            items: &[
                "Виправлено record_pong(): випадкові стрибки пінгу більше не збивають clock_offset_ms і Drift.",
                "Прибрано «залипання» червоної крапки після HardSeek (повернуто чутливі пороги 0.3 с / 1.5 с і паузу 0.9 с).",
                "Дедуплікація команд set_speed / set_pause / set_volume у libmpv (без зайвого спаму).",
                "Автовизначення Tailscale, Radmin VPN, Hamachi, ZeroTier, WireGuard, LAN і Porthole.",
            ],
        },
        Lang::En => WhatsNewContent {
            version: CURRENT_VERSION,
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.14",
            title: "What's New in CineCast",
            items: &[
                "Fixed record_pong(): sudden RTT spikes no longer corrupt clock_offset_ms or Drift.",
                "Fixed stuck red dot after HardSeek (restored responsive 0.3 s / 1.5 s thresholds and 0.9 s cooldown).",
                "Kept deduplicated set_speed / set_pause / set_volume calls inside libmpv.",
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

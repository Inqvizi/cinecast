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
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.12",
            title: "Що нового в CineCast",
            items: &[
                "Плавніше відтворення фільмів: збільшено буфер libmpv (64 МБ → 128 МБ, readahead 30 с).",
                "Прибрано зайві повторні виклики set_speed / set_pause / set_volume кожні 450 мс для усунення мікрофризів.",
                "Автовизначення мереж у вікні «Посилання»: Tailscale, Radmin VPN, Hamachi, ZeroTier, WireGuard, LAN і Porthole.",
                "Візуальний вибір вікон та екрана з живими превʼю.",
            ],
        },
        Lang::En => WhatsNewContent {
            version: CURRENT_VERSION,
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.12",
            title: "What's New in CineCast",
            items: &[
                "Smoother movie playback: increased libmpv cache buffer (64 MiB → 128 MiB, 30 s readahead).",
                "Eliminated redundant set_speed / set_pause / set_volume calls every 450 ms to reduce micro-stutters.",
                "Auto-detection in Share panel: Tailscale, Radmin VPN, Hamachi, ZeroTier, WireGuard, LAN, and Porthole.",
                "Visual window & screen picker grid with live thumbnails.",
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

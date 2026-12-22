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
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.11",
            title: "Що нового в CineCast",
            items: &[
                "Автовизначення мереж у вікні «Посилання»: Tailscale, Radmin VPN, Hamachi, ZeroTier, WireGuard, LAN і Porthole (TCP 38420).",
                "Копіювання потрібного прямого посилання в 1 клік + кнопка «Оновити».",
                "Автоматичний retry Cloudflare Tunnel (до 3 спроб) і режим --protocol http2.",
                "Візуальний вибір вікон та екрана з живими превʼю.",
            ],
        },
        Lang::En => WhatsNewContent {
            version: CURRENT_VERSION,
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.11",
            title: "What's New in CineCast",
            items: &[
                "Auto-detection in Share panel: Tailscale, Radmin VPN, Hamachi, ZeroTier, WireGuard, LAN, and Porthole (TCP 38420).",
                "1-click copy for any direct link plus a live Refresh button.",
                "Automatic Cloudflare Tunnel retry (up to 3 attempts) with --protocol http2.",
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

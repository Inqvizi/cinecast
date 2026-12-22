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
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.8",
            title: "Що нового в CineCast",
            items: &[
                "Виправлено чорний екран під час трансляції окремих вікон (DXGI crop + DWM fallback).",
                "Перемикання вікон, роздільної здатності, FPS і бітрейту на льоту прямо під час ефіру.",
                "Виправлено баг із посиланням api.trycloudflare.com у Cloudflare Tunnel.",
                "Автоматичне дозавантаження FFmpeg, FFprobe та Cloudflare Tunnel при першому використанні.",
            ],
        },
        Lang::En => WhatsNewContent {
            version: CURRENT_VERSION,
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.8",
            title: "What's New in CineCast",
            items: &[
                "Fixed black screen when capturing individual windows (DXGI region crop + DWM fallback).",
                "Switch windows, resolution, FPS, and bitrate live without stopping the stream.",
                "Fixed Cloudflare Tunnel bug that could pick api.trycloudflare.com.",
                "Automatic on-demand download of FFmpeg, FFprobe, and Cloudflare Tunnel on first use.",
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

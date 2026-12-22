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
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.6",
            title: "Що нового в CineCast",
            items: &[
                "Автоматичне дозавантаження FFmpeg, FFprobe та Cloudflare Tunnel при першому використанні (без winget і консолей).",
                "Легкий інсталятор (~39 МБ): завантажені утиліти зберігаються в папці програми й не перекачуються при оновленні.",
                "Автоперезапуск програми одразу після тихого оновлення в 1 клік.",
                "Плавна 60 fps анімація завантаження всередині кнопки «Оновлення».",
            ],
        },
        Lang::En => WhatsNewContent {
            version: CURRENT_VERSION,
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.6",
            title: "What's New in CineCast",
            items: &[
                "Automatic on-demand download of FFmpeg, FFprobe, and Cloudflare Tunnel on first use (no winget or console windows).",
                "Lightweight installer (~39 MB): downloaded tools persist across app updates without re-downloading.",
                "Automatic relaunch immediately after 1-click silent updates.",
                "Smooth 60 fps progress animation inside the Update button.",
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

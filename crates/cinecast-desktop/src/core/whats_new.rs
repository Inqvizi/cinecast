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
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.18",
            title: "Що нового в CineCast",
            items: &[
                "Нова панель налаштувань (іконка шестерні у верхній панелі): зовнішній вигляд, мережа, плеєр і оновлення в одному місці.",
                "Кольорові теми акценту: Бурштин (Amber), Кобальт (Cobalt), Смарагд (Emerald) і Графіт (Slate) з миттєвим застосуванням.",
                "Підтримка власного домену (Custom Domain) у Share Room — копіювання посилання в 1 клік прямо з ?key=...",
                "Перемикачі автоприховування панелей (2.5s / 5s / Вимк.), HW Decode (Авто / CPU), буфера відео (32 / 64 / 128 MB) та профілю синхронізації (Normal / Relaxed).",
            ],
        },
        Lang::En => WhatsNewContent {
            version: CURRENT_VERSION,
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.18",
            title: "What's New in CineCast",
            items: &[
                "New Settings drawer (gear icon in the top bar): appearance, network, playback, and app controls in one place.",
                "Live accent theme presets: Amber, Cobalt, Emerald, and Slate — applied instantly and saved locally.",
                "Custom Domain support in Share Room for 1-click copying of your own HTTPS tunnel link with ?key=...",
                "Added toggles for bar auto-hide (2.5s / 5s / Off), HW Decode (Auto / CPU), Buffer Cache (32 / 64 / 128 MB), and Sync Profile (Normal / Relaxed).",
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

use crate::core::i18n::Lang;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct WhatsNewContent {
    pub version: &'static str,
    pub release_url: &'static str,
    pub title: &'static str,
    pub items: &'static [&'static str],
}

/// Embedded release notes displayed once right after an in-place upgrade (Arke-style).
/// Opens instantaneously offline and automatically matches the active UI language.
pub fn current_whats_new(lang: Lang) -> WhatsNewContent {
    match lang {
        Lang::Uk => WhatsNewContent {
            version: CURRENT_VERSION,
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.4",
            title: "Що нового в CineCast",
            items: &[
                "Вікно «Що нового» одразу після оновлення (як в Arke, працює без інтернету).",
                "Перегляд нативної трансляції екрана прямо в будь-якому браузері (mpegts.js).",
                "Виправлено зникнення верхньої та нижньої панелей при частих кліках.",
                "Власне превʼю у хоста вимкнене за замовчуванням для меншої витрати RAM/CPU.",
                "Фірмова іконка CineCast у Windows та зрозумілі помилки українською й англійською.",
            ],
        },
        Lang::En => WhatsNewContent {
            version: CURRENT_VERSION,
            release_url: "https://github.com/Inqvizi/cinecast/releases/tag/v0.2.4",
            title: "What's New in CineCast",
            items: &[
                "Arke-style offline What's New dialog shown automatically once after upgrading.",
                "Watch native desktop Screen Share live inside any browser via mpegts.js.",
                "Fixed top and bottom controls disappearing during rapid clicks.",
                "Host self-preview disabled by default to cut RAM/CPU usage while streaming.",
                "Official CineCast Windows icon and clearer EN/UA error messages.",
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

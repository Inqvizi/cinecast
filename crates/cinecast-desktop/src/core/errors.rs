use crate::core::i18n::Lang;

/// Maps raw Rust / ffmpeg / cloudflared / OS / WebSocket error strings into clear,
/// actionable, human-friendly EN or UA messages so the user never sees cryptic logs.
pub fn humanize_error(raw: &str, lang: Lang) -> String {
    let lower = raw.to_ascii_lowercase();
    let ua = lang == Lang::Uk;

    if lower.contains("11001") || lower.contains("no such host") || lower.contains("dns") {
        return if ua {
            "Не вдалося знайти адресу кімнати. Перевір посилання або DNS (1.1.1.1)."
        } else {
            "Could not resolve room address. Check the link or DNS (1.1.1.1)."
        }
        .to_string();
    }
    if lower.contains("10061") || lower.contains("connection refused") {
        return if ua {
            "Хост не відповідає. Перевір, чи запущений CineCast у друга."
        } else {
            "Host is not responding. Make sure CineCast is running on the host PC."
        }
        .to_string();
    }
    if lower.contains("timed out") || lower.contains("timeout") {
        return if ua {
            "Час очікування вичерпано. Перевір інтернет і спробуй ще раз."
        } else {
            "Connection timed out. Check your network and try again."
        }
        .to_string();
    }
    if lower.contains("ffmpeg not found") {
        return if ua {
            "FFmpeg не знайдено. Встанови FFmpeg або вкажи шлях у CINECAST_FFMPEG."
        } else {
            "FFmpeg not found. Install FFmpeg or set CINECAST_FFMPEG."
        }
        .to_string();
    }
    if lower.contains("cloudflared not found") {
        return if ua {
            "cloudflared не знайдено. Встанови cloudflared для публічного посилання."
        } else {
            "cloudflared not found. Install cloudflared to share a public link."
        }
        .to_string();
    }
    if lower.contains("ddagrab")
        || lower.contains("gdigrab")
        || lower.contains("empty window title")
        || lower.contains("screen capture")
    {
        return if ua {
            "Не вдалося захопити вибране вікно або екран. Спробуй «Весь екран (DXGI)»."
        } else {
            "Could not capture the selected window or screen. Try Full Screen (DXGI)."
        }
        .to_string();
    }
    if lower.contains("401")
        || lower.contains("unauthorized")
        || lower.contains("invalid pin")
        || lower.contains("invalid key")
    {
        return if ua {
            "Невірний PIN-код або ключ доступу до кімнати."
        } else {
            "Invalid room PIN or access key."
        }
        .to_string();
    }
    if lower.contains("libmpv") {
        return if ua {
            "Не вдалося завантажити libmpv-2.dll. Поклади файл поруч із cinecast-desktop.exe."
        } else {
            "Could not load libmpv-2.dll. Keep it in the same folder as cinecast-desktop.exe."
        }
        .to_string();
    }
    if lower.contains("no active media") {
        return if ua {
            "Хост ще не вибрав фільм."
        } else {
            "The host hasn't opened a movie yet."
        }
        .to_string();
    }
    if lower.contains("update download failed") || lower.contains("curl failed") {
        return if ua {
            "Не вдалося завантажити оновлення. Перевір інтернет або скачай із GitHub."
        } else {
            "Could not download update. Check your connection or grab it from GitHub."
        }
        .to_string();
    }
    if lower.contains("broken pipe") || lower.contains("connection reset") {
        return if ua {
            "Зʼєднання з кімнатою перервалося. Спробуй підключитися ще раз."
        } else {
            "Connection to the room was lost. Please reconnect."
        }
        .to_string();
    }

    // Truncate long unknown errors cleanly so banners/toasts never overflow.
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return if ua {
            "Сталася невідома помилка. Спробуй ще раз."
        } else {
            "An unexpected error occurred. Please try again."
        }
        .to_string();
    }
    if trimmed.chars().count() > 110 {
        format!("{}...", trimmed.chars().take(107).collect::<String>())
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_common_errors_to_en_and_uk() {
        let dns_uk = humanize_error("IO error: No such host is known. (os error 11001)", Lang::Uk);
        assert!(dns_uk.contains("DNS"));

        let dns_en = humanize_error("os error 11001", Lang::En);
        assert!(dns_en.contains("DNS"));

        let ff_uk = humanize_error("ffmpeg not found on PATH", Lang::Uk);
        assert!(ff_uk.contains("FFmpeg"));

        let cap_en = humanize_error("failed to start screen capture ffmpeg: boom", Lang::En);
        assert!(cap_en.contains("DXGI"));

        let long = humanize_error(&"x".repeat(200), Lang::En);
        assert!(long.ends_with("...") && long.len() <= 112);
    }
}

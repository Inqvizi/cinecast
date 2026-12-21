use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

const EN_JSON: &str = include_str!("../../../../src/i18n/locales/en.json");
const UK_JSON: &str = include_str!("../../../../src/i18n/locales/uk.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    En,
    Uk,
}

impl Lang {
    pub fn detect() -> Self {
        for var in ["LC_ALL", "LANG"] {
            if let Ok(val) = std::env::var(var) {
                if val.to_lowercase().starts_with("uk") {
                    return Self::Uk;
                }
            }
        }
        Self::En
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::En => "EN / UA",
            Self::Uk => "UA / EN",
        }
    }

    pub fn toggle(&self) -> Self {
        match self {
            Self::En => Self::Uk,
            Self::Uk => Self::En,
        }
    }
}

pub struct I18n {
    #[allow(dead_code)]
    en: HashMap<String, String>,
    #[allow(dead_code)]
    uk: HashMap<String, String>,
}

impl I18n {
    pub fn load() -> Self {
        Self {
            en: flatten_json(EN_JSON),
            uk: flatten_json(UK_JSON),
        }
    }

    #[allow(dead_code)]
    pub fn t<'a>(&'a self, lang: Lang, key: &'a str) -> &'a str {
        let map = match lang {
            Lang::En => &self.en,
            Lang::Uk => &self.uk,
        };
        map.get(key)
            .or_else(|| self.en.get(key))
            .map(|s| s.as_str())
            .unwrap_or(key)
    }

    /// Returns concise localized label for desktop-native sections.
    pub fn ui(&self, lang: Lang, en: &'static str, uk: &'static str) -> &'static str {
        match lang {
            Lang::En => en,
            Lang::Uk => uk,
        }
    }
}

fn flatten_json(raw: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Ok(Value::Object(root)) = serde_json::from_str::<Value>(raw) {
        flatten_value("", &Value::Object(root), &mut out);
    }
    out
}

fn flatten_value(prefix: &str, value: &Value, out: &mut HashMap<String, String>) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                let next = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten_value(&next, v, out);
            }
        }
        Value::String(s) => {
            out.insert(prefix.to_string(), s.clone());
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_embedded_en_and_uk_locales() {
        let i18n = I18n::load();
        assert!(!i18n.en.is_empty());
        assert!(!i18n.uk.is_empty());
        assert_eq!(i18n.en.len(), i18n.uk.len());
    }
}

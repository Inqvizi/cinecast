#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Sub,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MpvTrack {
    pub id: i64,
    pub kind: TrackKind,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub codec: Option<String>,
    pub selected: bool,
}

impl MpvTrack {
    pub fn display_label(&self) -> String {
        let mut parts = Vec::new();
        if let Some(title) = &self.title {
            if !title.is_empty() {
                parts.push(title.clone());
            }
        }
        if let Some(lang) = &self.lang {
            if !lang.is_empty() {
                parts.push(lang.to_uppercase());
            }
        }
        if let Some(codec) = &self.codec {
            if !codec.is_empty() {
                parts.push(codec.to_uppercase());
            }
        }
        if parts.is_empty() {
            format!("Track #{}", self.id)
        } else {
            parts.join(" · ")
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MpvSnapshot {
    pub time_pos: f64,
    pub duration: f64,
    #[allow(dead_code)]
    pub paused: bool,
    pub cache_duration: f64,
    pub hwdec: Option<String>,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub tracks: Vec<MpvTrack>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_track_display_labels() {
        let t = MpvTrack {
            id: 2,
            kind: TrackKind::Audio,
            title: Some("Dub".into()),
            lang: Some("ukr".into()),
            codec: Some("ac3".into()),
            selected: true,
        };
        assert_eq!(t.display_label(), "Dub · UKR · AC3");
    }
}

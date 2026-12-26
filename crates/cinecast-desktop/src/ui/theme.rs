use gpui::{rgba, Rgba};

/// Utilitarian dark palette matching CineCast's AGENTS.md design tokens.
pub const BG: u32 = 0x0b0c0eff; // #0B0C0E
pub const SURFACE: u32 = 0x14161aff; // #14161A
pub const ELEVATED: u32 = 0x1c1f26ff; // #1C1F26
pub const HOVER: u32 = 0x242832ff; // #242832
pub const BORDER: u32 = 0xffffff1f; // rgba(255,255,255,0.12)
pub const BORDER_ACTIVE: u32 = 0xffffff42; // rgba(255,255,255,0.26)

pub const TEXT_PRIMARY: u32 = 0xf2f3_f5ff; // #F2F3F5
pub const TEXT_SECONDARY: u32 = 0xb4b8_c2ff; // #B4B8C2
pub const TEXT_MUTED: u32 = 0x8e95_a4ff; // #8E95A4

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccentPreset {
    #[default]
    Amber,
    Cobalt,
    Emerald,
    Slate,
}

#[derive(Debug, Clone, Copy)]
pub struct AccentPalette {
    pub primary: u32,
    pub hover: u32,
    pub soft: u32,
}

impl AccentPreset {
    pub const fn all() -> [AccentPreset; 4] {
        [
            AccentPreset::Amber,
            AccentPreset::Cobalt,
            AccentPreset::Emerald,
            AccentPreset::Slate,
        ]
    }

    pub const fn palette(self) -> AccentPalette {
        match self {
            AccentPreset::Amber => AccentPalette {
                primary: 0xe594_3cff,
                hover: 0xf0a4_4eff,
                soft: 0xe594_3c26,
            },
            AccentPreset::Cobalt => AccentPalette {
                primary: 0x4f9c_f9ff,
                hover: 0x6fb0_ffff,
                soft: 0x4f9c_f926,
            },
            AccentPreset::Emerald => AccentPalette {
                primary: 0x2ec4_86ff,
                hover: 0x46d6_9bff,
                soft: 0x2ec4_8626,
            },
            AccentPreset::Slate => AccentPalette {
                primary: 0xd6da_e2ff,
                hover: 0xeded_efff,
                soft: 0xd6da_e224,
            },
        }
    }
}

pub const STATUS_OK: u32 = 0x22c5_5eff; // #22C55E
pub const STATUS_WARN: u32 = 0xeab3_08ff; // #EAB308
pub const STATUS_ERR: u32 = 0xef44_44ff; // #EF4444

#[inline]
pub fn c(hex: u32) -> Rgba {
    rgba(hex)
}

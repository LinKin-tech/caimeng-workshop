use eframe::egui::Color32;

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatternKind {
    Constellations,
    Mist,
    Embers,
    Waves,
    Petals,
    Grid,
}

#[derive(Clone, Copy, Debug)]
pub struct ThemePalette {
    pub bg: Color32,
    pub bg_alt: Color32,
    pub sidebar: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub input_bg: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub secondary: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_faint: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub selection: Color32,
    pub shadow: Color32,
}

#[derive(Clone, Copy, Debug)]
pub struct ThemeDef {
    pub id: &'static str,
    pub name: &'static str,
    pub tagline: &'static str,
    pub is_dark: bool,
    pub radius: f32,
    pub pattern: PatternKind,
    pub palette: ThemePalette,
}

impl ThemeDef {
    pub fn p(&self) -> &ThemePalette {
        &self.palette
    }
}

const NEBULA: ThemeDef = ThemeDef {
    id: "nebula",
    name: "星云紫境",
    tagline: "深靛星云与薰衣草极光，适合夜间长时间校译",
    is_dark: true,
    radius: 14.0,
    pattern: PatternKind::Constellations,
    palette: ThemePalette {
        bg: rgb(0x0E1024),
        bg_alt: rgb(0x12152E),
        sidebar: rgb(0x0A0C1C),
        panel: rgb(0x151936),
        card: rgb(0x1B2044),
        card_hover: rgb(0x252B57),
        input_bg: rgb(0x0F1229),
        accent: rgb(0x8B7CFF),
        accent_hover: rgb(0xA79BFF),
        accent_soft: rgb(0x2B2A5E),
        secondary: rgb(0x37D6C4),
        text: rgb(0xF2F1FF),
        text_muted: rgb(0xA9A9C8),
        text_faint: rgb(0x6F7196),
        border: rgb(0x2B305C),
        border_strong: rgb(0x414887),
        success: rgb(0x4ED6A0),
        warning: rgb(0xFFC65C),
        danger: rgb(0xFF6B8A),
        selection: rgb(0x343A7A),
        shadow: rgb(0x070813),
    },
};

const PINE: ThemeDef = ThemeDef {
    id: "pine",
    name: "雾松青岚",
    tagline: "浅鼠尾草纸面与森绿点缀，清爽明亮",
    is_dark: false,
    radius: 12.0,
    pattern: PatternKind::Mist,
    palette: ThemePalette {
        bg: rgb(0xEEF3EC),
        bg_alt: rgb(0xE6EEE4),
        sidebar: rgb(0xDDE9DB),
        panel: rgb(0xF7FAF5),
        card: rgb(0xFFFFFF),
        card_hover: rgb(0xF0F6EE),
        input_bg: rgb(0xF1F6EF),
        accent: rgb(0x2E7D5B),
        accent_hover: rgb(0x25684B),
        accent_soft: rgb(0xCFE7D9),
        secondary: rgb(0xC98B4A),
        text: rgb(0x1D2E27),
        text_muted: rgb(0x546B61),
        text_faint: rgb(0x83968D),
        border: rgb(0xCBDCCF),
        border_strong: rgb(0xA9C5B5),
        success: rgb(0x2E8B63),
        warning: rgb(0xB8751A),
        danger: rgb(0xC44545),
        selection: rgb(0xC5E2D2),
        shadow: rgb(0xC8D6CC),
    },
};

const AMBER: ThemeDef = ThemeDef {
    id: "amber",
    name: "琥珀黄昏",
    tagline: "暖棕、梅子与蜂蜜金，像壁炉旁的一杯热茶",
    is_dark: true,
    radius: 16.0,
    pattern: PatternKind::Embers,
    palette: ThemePalette {
        bg: rgb(0x1A1210),
        bg_alt: rgb(0x221815),
        sidebar: rgb(0x140E0C),
        panel: rgb(0x261B18),
        card: rgb(0x30221E),
        card_hover: rgb(0x3D2B25),
        input_bg: rgb(0x1D1411),
        accent: rgb(0xF0A24A),
        accent_hover: rgb(0xFFB866),
        accent_soft: rgb(0x4A3020),
        secondary: rgb(0xE36D6D),
        text: rgb(0xFFF2E3),
        text_muted: rgb(0xC9AC98),
        text_faint: rgb(0x8F7464),
        border: rgb(0x4A342B),
        border_strong: rgb(0x6B4A3A),
        success: rgb(0x82C98A),
        warning: rgb(0xFFD166),
        danger: rgb(0xFF6B6B),
        selection: rgb(0x5A3B29),
        shadow: rgb(0x0C0807),
    },
};

const ABYSS: ThemeDef = ThemeDef {
    id: "abyss",
    name: "深海潮汐",
    tagline: "海军蓝与磷光青绿，沉静专注的深色工作台",
    is_dark: true,
    radius: 10.0,
    pattern: PatternKind::Waves,
    palette: ThemePalette {
        bg: rgb(0x071722),
        bg_alt: rgb(0x0A1E2C),
        sidebar: rgb(0x05121B),
        panel: rgb(0x0D2535),
        card: rgb(0x123044),
        card_hover: rgb(0x1A4159),
        input_bg: rgb(0x081A26),
        accent: rgb(0x2EC4B6),
        accent_hover: rgb(0x58DED0),
        accent_soft: rgb(0x123F46),
        secondary: rgb(0x5AA9FF),
        text: rgb(0xEAF8FF),
        text_muted: rgb(0x9CBFD0),
        text_faint: rgb(0x5E8497),
        border: rgb(0x1E455A),
        border_strong: rgb(0x2F607A),
        success: rgb(0x42D392),
        warning: rgb(0xFFC857),
        danger: rgb(0xFF6B7A),
        selection: rgb(0x1B4B5F),
        shadow: rgb(0x030B11),
    },
};

const SAKURA: ThemeDef = ThemeDef {
    id: "sakura",
    name: "绯樱纸笺",
    tagline: "浅粉和纸与莓红印章，温柔细腻的亮色主题",
    is_dark: false,
    radius: 14.0,
    pattern: PatternKind::Petals,
    palette: ThemePalette {
        bg: rgb(0xFBF1F1),
        bg_alt: rgb(0xF6E6E8),
        sidebar: rgb(0xF2DDE1),
        panel: rgb(0xFFF9F9),
        card: rgb(0xFFFFFF),
        card_hover: rgb(0xFFF1F3),
        input_bg: rgb(0xFDF5F5),
        accent: rgb(0xD44D73),
        accent_hover: rgb(0xBB3B60),
        accent_soft: rgb(0xF6D3DC),
        secondary: rgb(0x8A6FD1),
        text: rgb(0x3A2028),
        text_muted: rgb(0x7B5863),
        text_faint: rgb(0xA98791),
        border: rgb(0xEBCBD3),
        border_strong: rgb(0xD9A8B5),
        success: rgb(0x3A9D74),
        warning: rgb(0xC5841B),
        danger: rgb(0xC93C4F),
        selection: rgb(0xF4CBD6),
        shadow: rgb(0xE3CCD1),
    },
};

const GRAPHITE: ThemeDef = ThemeDef {
    id: "graphite",
    name: "极夜石墨",
    tagline: "炭黑网格与荧光青柠，冷静克制的极客风格",
    is_dark: true,
    radius: 8.0,
    pattern: PatternKind::Grid,
    palette: ThemePalette {
        bg: rgb(0x101214),
        bg_alt: rgb(0x15181B),
        sidebar: rgb(0x0B0D0F),
        panel: rgb(0x181C1F),
        card: rgb(0x1F2428),
        card_hover: rgb(0x2A3035),
        input_bg: rgb(0x121518),
        accent: rgb(0xC7F464),
        accent_hover: rgb(0xD8FF7A),
        accent_soft: rgb(0x303A24),
        secondary: rgb(0xFF8A4C),
        text: rgb(0xF2F5F3),
        text_muted: rgb(0xA8B0AD),
        text_faint: rgb(0x6C7572),
        border: rgb(0x2C3337),
        border_strong: rgb(0x424C51),
        success: rgb(0x7ED957),
        warning: rgb(0xFFC857),
        danger: rgb(0xFF5C6C),
        selection: rgb(0x37422B),
        shadow: rgb(0x050607),
    },
};

pub const THEMES: &[ThemeDef] = &[NEBULA, PINE, AMBER, ABYSS, SAKURA, GRAPHITE];

pub fn theme_by_id(id: &str) -> ThemeDef {
    THEMES
        .iter()
        .copied()
        .find(|t| t.id == id)
        .unwrap_or(NEBULA)
}

pub fn theme_index(id: &str) -> usize {
    THEMES.iter().position(|t| t.id == id).unwrap_or(0)
}

/// 将主色与背景混合，用于悬停、选中与柔和底色。
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}

pub fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_least_five_distinct_themes_with_complete_palettes() {
        assert!(THEMES.len() >= 5);
        let mut ids = std::collections::HashSet::new();
        let mut accents = std::collections::HashSet::new();
        for t in THEMES {
            assert!(ids.insert(t.id));
            assert!(accents.insert(t.palette.accent.to_array()));
            assert_ne!(t.palette.bg, t.palette.card);
            assert_ne!(t.palette.text, t.palette.bg);
            assert_ne!(t.palette.accent, t.palette.bg);
            assert!(t.radius >= 8.0);
        }
        assert!(THEMES.iter().any(|t| t.is_dark));
        assert!(THEMES.iter().any(|t| !t.is_dark));
        assert_eq!(theme_by_id("missing").id, "nebula");
    }
}

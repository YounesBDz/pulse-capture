//! Pulse Capture Design System — MIDNIGHT PULSE Official Color Tokens & Theme Presets.

#![allow(dead_code)]

use egui::Color32;

#[derive(Clone, Copy)]
pub struct Palette {
    // Surfaces & Borders
    pub bg: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub elevated: Color32,
    pub recessed: Color32,
    pub border: Color32,
    // Brand
    pub primary: Color32,
    pub primary_hover: Color32,
    pub primary_pressed: Color32,
    pub accent: Color32,
    pub cyan_dark: Color32,
    // Recording & Status
    pub recording: Color32,
    pub recording_dark: Color32,
    pub recording_glow: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    // Typography
    pub text: Color32,
    pub muted: Color32,
    pub disabled: Color32,
    pub is_dark: bool,
}

/// Official MIDNIGHT PULSE Dark Palette (Default).
pub const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x09, 0x0B, 0x11),
    sidebar: Color32::from_rgb(0x10, 0x15, 0x1E),
    surface: Color32::from_rgb(0x17, 0x1D, 0x29),
    surface_hover: Color32::from_rgb(0x20, 0x29, 0x38),
    elevated: Color32::from_rgb(0x25, 0x2E, 0x3D),
    recessed: Color32::from_rgb(0x0C, 0x10, 0x18),
    border: Color32::from_rgb(0x30, 0x39, 0x4A),
    primary: Color32::from_rgb(0x8B, 0x78, 0xFF),
    primary_hover: Color32::from_rgb(0xA9, 0x9B, 0xFF),
    primary_pressed: Color32::from_rgb(0x76, 0x65, 0xE8),
    accent: Color32::from_rgb(0x35, 0xD7, 0xE8),
    cyan_dark: Color32::from_rgb(0x08, 0x7F, 0xAD),
    recording: Color32::from_rgb(0xFF, 0x4F, 0x70),
    recording_dark: Color32::from_rgb(0xD9, 0x2E, 0x50),
    recording_glow: Color32::from_rgb(0xFF, 0x84, 0x98),
    success: Color32::from_rgb(0x45, 0xDB, 0x9B),
    warning: Color32::from_rgb(0xF2, 0xB8, 0x4B),
    error: Color32::from_rgb(0xF0, 0x44, 0x55),
    text: Color32::from_rgb(0xF2, 0xF5, 0xFC),
    muted: Color32::from_rgb(0x89, 0x97, 0xAC),
    disabled: Color32::from_rgb(0x58, 0x65, 0x79),
    is_dark: true,
};

/// Midnight Indigo Variant.
pub const MIDNIGHT: Palette = Palette {
    bg: Color32::from_rgb(0x0A, 0x0B, 0x14),
    sidebar: Color32::from_rgb(0x11, 0x13, 0x20),
    surface: Color32::from_rgb(0x16, 0x1A, 0x2B),
    surface_hover: Color32::from_rgb(0x1E, 0x24, 0x3A),
    elevated: Color32::from_rgb(0x23, 0x2A, 0x42),
    recessed: Color32::from_rgb(0x0D, 0x0F, 0x1A),
    border: Color32::from_rgb(0x2D, 0x36, 0x52),
    primary: Color32::from_rgb(0x5B, 0x8C, 0xFF),
    primary_hover: Color32::from_rgb(0x7D, 0xA4, 0xFF),
    primary_pressed: Color32::from_rgb(0x44, 0x72, 0xE8),
    accent: Color32::from_rgb(0x38, 0xBD, 0xF8),
    cyan_dark: Color32::from_rgb(0x08, 0x7F, 0xAD),
    recording: Color32::from_rgb(0xFF, 0x4F, 0x70),
    recording_dark: Color32::from_rgb(0xD9, 0x2E, 0x50),
    recording_glow: Color32::from_rgb(0xFF, 0x84, 0x98),
    success: Color32::from_rgb(0x45, 0xDB, 0x9B),
    warning: Color32::from_rgb(0xF2, 0xB8, 0x4B),
    error: Color32::from_rgb(0xF0, 0x44, 0x55),
    text: Color32::from_rgb(0xF8, 0xFA, 0xFC),
    muted: Color32::from_rgb(0x94, 0xA3, 0xB8),
    disabled: Color32::from_rgb(0x58, 0x65, 0x79),
    is_dark: true,
};

/// OLED Stealth Dark Palette.
pub const OLED: Palette = Palette {
    bg: Color32::from_rgb(0x05, 0x07, 0x0B),
    sidebar: Color32::from_rgb(0x0B, 0x0F, 0x17),
    surface: Color32::from_rgb(0x11, 0x17, 0x24),
    surface_hover: Color32::from_rgb(0x18, 0x20, 0x30),
    elevated: Color32::from_rgb(0x1E, 0x27, 0x3A),
    recessed: Color32::from_rgb(0x07, 0x0A, 0x10),
    border: Color32::from_rgb(0x28, 0x34, 0x4A),
    primary: Color32::from_rgb(0x22, 0xC5, 0x5E),
    primary_hover: Color32::from_rgb(0x4A, 0xDE, 0x80),
    primary_pressed: Color32::from_rgb(0x16, 0xA3, 0x4A),
    accent: Color32::from_rgb(0x35, 0xD7, 0xE8),
    cyan_dark: Color32::from_rgb(0x08, 0x7F, 0xAD),
    recording: Color32::from_rgb(0xFF, 0x4F, 0x70),
    recording_dark: Color32::from_rgb(0xD9, 0x2E, 0x50),
    recording_glow: Color32::from_rgb(0xFF, 0x84, 0x98),
    success: Color32::from_rgb(0x45, 0xDB, 0x9B),
    warning: Color32::from_rgb(0xF2, 0xB8, 0x4B),
    error: Color32::from_rgb(0xF0, 0x44, 0x55),
    text: Color32::from_rgb(0xF8, 0xFA, 0xFC),
    muted: Color32::from_rgb(0x94, 0xA3, 0xB8),
    disabled: Color32::from_rgb(0x58, 0x65, 0x79),
    is_dark: true,
};

/// Crimson Pro Palette.
pub const CRIMSON: Palette = Palette {
    bg: Color32::from_rgb(0x0C, 0x09, 0x0D),
    sidebar: Color32::from_rgb(0x14, 0x10, 0x16),
    surface: Color32::from_rgb(0x1C, 0x16, 0x1F),
    surface_hover: Color32::from_rgb(0x25, 0x1D, 0x2A),
    elevated: Color32::from_rgb(0x2C, 0x23, 0x32),
    recessed: Color32::from_rgb(0x10, 0x0C, 0x12),
    border: Color32::from_rgb(0x3A, 0x2E, 0x40),
    primary: Color32::from_rgb(0xF4, 0x3F, 0x5E),
    primary_hover: Color32::from_rgb(0xFB, 0x71, 0x85),
    primary_pressed: Color32::from_rgb(0xD9, 0x2E, 0x50),
    accent: Color32::from_rgb(0x35, 0xD7, 0xE8),
    cyan_dark: Color32::from_rgb(0x08, 0x7F, 0xAD),
    recording: Color32::from_rgb(0xFF, 0x4F, 0x70),
    recording_dark: Color32::from_rgb(0xD9, 0x2E, 0x50),
    recording_glow: Color32::from_rgb(0xFF, 0x84, 0x98),
    success: Color32::from_rgb(0x45, 0xDB, 0x9B),
    warning: Color32::from_rgb(0xF2, 0xB8, 0x4B),
    error: Color32::from_rgb(0xF0, 0x44, 0x55),
    text: Color32::from_rgb(0xFA, 0xF5, 0xF8),
    muted: Color32::from_rgb(0xA6, 0x96, 0xAD),
    disabled: Color32::from_rgb(0x69, 0x5A, 0x70),
    is_dark: true,
};

/// High-Contrast Light Palette (WCAG AA >= 4.5:1).
pub const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xF2, 0xF5, 0xFA),
    sidebar: Color32::from_rgb(0xEA, 0xEE, 0xF6),
    surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    surface_hover: Color32::from_rgb(0xF1, 0xF4, 0xFB),
    elevated: Color32::from_rgb(0xEE, 0xF2, 0xF9),
    recessed: Color32::from_rgb(0xE4, 0xE9, 0xF3),
    border: Color32::from_rgb(0xCE, 0xD6, 0xE4),
    primary: Color32::from_rgb(0x6D, 0x56, 0xE8),
    primary_hover: Color32::from_rgb(0x7E, 0x69, 0xF2),
    primary_pressed: Color32::from_rgb(0x5B, 0x45, 0xD1),
    accent: Color32::from_rgb(0x08, 0x91, 0xB2),
    cyan_dark: Color32::from_rgb(0x0E, 0x74, 0x90),
    recording: Color32::from_rgb(0xE1, 0x1D, 0x48),
    recording_dark: Color32::from_rgb(0xBE, 0x12, 0x3C),
    recording_glow: Color32::from_rgb(0xFB, 0x71, 0x85),
    success: Color32::from_rgb(0x05, 0x96, 0x69),
    warning: Color32::from_rgb(0xC2, 0x78, 0x03),
    error: Color32::from_rgb(0xDC, 0x26, 0x26),
    text: Color32::from_rgb(0x0F, 0x17, 0x2A),
    muted: Color32::from_rgb(0x4B, 0x5A, 0x72),
    disabled: Color32::from_rgb(0x94, 0xA3, 0xB8),
    is_dark: false,
};

/// Selectable theme presets.
pub const THEME_PRESETS: &[(&str, &str, &str, Palette)] = &[
    (
        "dark",
        "Midnight Pulse",
        "Official violet, cyan & graphite",
        DARK,
    ),
    (
        "midnight",
        "Midnight Indigo",
        "Deep indigo with electric blue",
        MIDNIGHT,
    ),
    ("oled", "OLED Stealth", "Near-black OLED with emerald", OLED),
    (
        "crimson",
        "Crimson Pro",
        "Dark slate with crimson accents",
        CRIMSON,
    ),
    ("light", "Crisp Light", "High-contrast light mode", LIGHT),
];

/// Resolves a persisted theme key to its `Palette` safely.
pub fn palette_for_theme(theme_key: &str) -> Palette {
    match theme_key.trim().to_ascii_lowercase().as_str() {
        "midnight" => MIDNIGHT,
        "oled" => OLED,
        "crimson" => CRIMSON,
        "light" => LIGHT,
        _ => DARK,
    }
}

#[inline]
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 * inv + b.r() as f32 * t).round() as u8,
        (a.g() as f32 * inv + b.g() as f32 * t).round() as u8,
        (a.b() as f32 * inv + b.b() as f32 * t).round() as u8,
        (a.a() as f32 * inv + b.a() as f32 * t).round() as u8,
    )
}

#[inline]
pub fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_five_themes_resolve_without_error() {
        assert_eq!(THEME_PRESETS.len(), 5);
        assert!(palette_for_theme("dark").is_dark);
        assert!(palette_for_theme("midnight").is_dark);
        assert!(palette_for_theme("oled").is_dark);
        assert!(palette_for_theme("crimson").is_dark);
        assert!(!palette_for_theme("light").is_dark);
        assert!(palette_for_theme("nonexistent").is_dark);
    }
}

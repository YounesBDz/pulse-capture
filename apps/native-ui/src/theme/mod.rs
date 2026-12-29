//! Pulse Capture Design System root module.

pub mod colors;
pub mod gradients;
pub mod spacing;
pub mod typography;

pub use colors::{DARK, Palette, THEME_PRESETS, lerp_color, palette_for_theme, with_alpha};
pub use typography::{setup_fonts, sora};

use egui::{
    Color32, ColorImage, CornerRadius, Shadow, Stroke, TextureHandle, TextureOptions, Visuals,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordVisualState {
    Idle,
    Recording,
    Paused,
}

/// Loads the embedded Pulse Capture brand icon as a GPU texture.
pub fn load_logo_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let bytes = include_bytes!("../../../../assets/brand/icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_img = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("pulse_logo", color_img, TextureOptions::LINEAR))
}

/// Applies the selected theme preset to `egui::Visuals` and returns its `Palette`.
pub fn apply_theme_visuals(ctx: &egui::Context, theme_key: &str) -> Palette {
    let p = palette_for_theme(theme_key);
    apply_palette_visuals(ctx, p);
    p
}

fn apply_palette_visuals(ctx: &egui::Context, p: Palette) {
    let mut v = if p.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.recessed;
    v.faint_bg_color = p.elevated;
    v.override_text_color = Some(p.text);

    let r = CornerRadius::same(spacing::RADIUS_SM + 2);
    v.widgets.noninteractive.bg_fill = p.surface;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.noninteractive.corner_radius = r;

    v.widgets.inactive.bg_fill = p.elevated;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.corner_radius = r;

    v.widgets.hovered.bg_fill = lerp_color(p.elevated, p.primary, 0.14);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, lerp_color(p.border, p.primary, 0.7));
    v.widgets.hovered.corner_radius = r;

    v.widgets.active.bg_fill = p.primary;
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.active.corner_radius = r;

    v.selection.bg_fill = with_alpha(p.primary, 195);
    v.selection.stroke = Stroke::new(1.0, p.accent);

    v.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(if p.is_dark { 125 } else { 32 }),
    };

    ctx.set_visuals(v);
}

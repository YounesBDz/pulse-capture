//! Pulse Capture Design System tokens, Sora/Inter bundled fonts, and logo helpers for `egui`.

use std::sync::Arc;

use egui::{
    Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, Frame, Margin, Pos2,
    Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2, Visuals,
};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub raised: Color32,
    pub border: Color32,
    pub primary: Color32,
    pub accent: Color32,
    pub recording: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub text: Color32,
    pub muted: Color32,
}

pub const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x0B, 0x0D, 0x14),
    surface: Color32::from_rgb(0x14, 0x18, 0x26),
    raised: Color32::from_rgb(0x1D, 0x23, 0x35),
    border: Color32::from_rgb(0x2A, 0x31, 0x48),
    primary: Color32::from_rgb(0x7C, 0x5C, 0xFF),
    accent: Color32::from_rgb(0x22, 0xD3, 0xEE),
    recording: Color32::from_rgb(0xFF, 0x4D, 0x6A),
    success: Color32::from_rgb(0x34, 0xD3, 0x99),
    warning: Color32::from_rgb(0xFB, 0xBF, 0x24),
    text: Color32::from_rgb(0xF4, 0xF6, 0xFB),
    muted: Color32::from_rgb(0x9A, 0xA3, 0xBA),
};

pub const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xF4, 0xF6, 0xFB),
    surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    raised: Color32::from_rgb(0xEE, 0xF1, 0xF8),
    border: Color32::from_rgb(0xD7, 0xDE, 0xEE),
    primary: Color32::from_rgb(0x6C, 0x47, 0xFF),
    accent: Color32::from_rgb(0x08, 0x91, 0xB2),
    recording: Color32::from_rgb(0xE1, 0x1D, 0x48),
    success: Color32::from_rgb(0x05, 0x96, 0x69),
    warning: Color32::from_rgb(0xD9, 0x77, 0x06),
    text: Color32::from_rgb(0x0F, 0x17, 0x2A),
    muted: Color32::from_rgb(0x52, 0x60, 0x7A),
};

/// Registers locally bundled **Inter** (UI text) and **Sora** (display headings) in `egui`.
pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/Inter.ttf"
        ))),
    );
    fonts.font_data.insert(
        "Sora".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/Sora.ttf"
        ))),
    );

    // Proportional -> Inter primary, default fallback second
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "Inter".to_owned());

    // Custom named family "Sora" for headings & brand display text
    fonts.families.insert(
        FontFamily::Name("Sora".into()),
        vec!["Sora".to_owned(), "Inter".to_owned()],
    );

    ctx.set_fonts(fonts);
}

pub fn sora_font(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("Sora".into()))
}

/// Loads the embedded 256×256 Pulse Capture logo PNG as a GPU texture.
pub fn load_logo_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let bytes = include_bytes!("../../desktop/src-tauri/icons/icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_img = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("pulse_logo", color_img, TextureOptions::LINEAR))
}

pub fn apply_visuals(ctx: &egui::Context, dark: bool) -> Palette {
    let p = if dark { DARK } else { LIGHT };
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.raised;
    v.faint_bg_color = p.raised;
    v.override_text_color = Some(p.text);
    v.widgets.noninteractive.bg_fill = p.surface;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(10);
    v.widgets.inactive.bg_fill = p.raised;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.corner_radius = CornerRadius::same(10);
    v.widgets.hovered.bg_fill = p.border;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.primary);
    v.widgets.hovered.corner_radius = CornerRadius::same(10);
    v.widgets.active.bg_fill = p.primary;
    v.widgets.active.corner_radius = CornerRadius::same(10);
    v.selection.bg_fill = p.primary;
    v.selection.stroke = Stroke::new(1.0, p.accent);
    ctx.set_visuals(v);
    p
}

pub fn card_frame(p: Palette) -> Frame {
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
}

/// Primary smooth violet-to-cyan gradient pill button (or solid recording-red when active).
pub fn primary_action_button(
    ui: &mut Ui,
    label: &str,
    bg_override: Option<Color32>,
    _p: Palette,
) -> egui::Response {
    let desired = Vec2::new(196.0, 42.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    let painter = ui.painter();

    if let Some(c) = bg_override {
        let fill = if response.hovered() {
            c.linear_multiply(1.08)
        } else {
            c
        };
        painter.rect_filled(rect, CornerRadius::same(12), fill);
    } else {
        // Smooth horizontal multi-step gradient (#7C5CFF -> #22D3EE) clipped inside rounded rect.
        let steps = 24usize;
        let w = rect.width() / steps as f32;
        let boost = if response.hovered() { 1.08 } else { 1.0 };
        for i in 0..steps {
            let t = i as f32 / (steps - 1) as f32;
            let r = ((0x7C as f32 * (1.0 - t) + 0x22 as f32 * t) * boost).min(255.0) as u8;
            let g = ((0x5C as f32 * (1.0 - t) + 0xD3 as f32 * t) * boost).min(255.0) as u8;
            let b = ((0xFF as f32 * (1.0 - t) + 0xEE as f32 * t) * boost).min(255.0) as u8;
            let seg = Rect::from_min_max(
                Pos2::new(rect.left() + i as f32 * w, rect.top()),
                Pos2::new(rect.left() + (i + 1) as f32 * w + 0.6, rect.bottom()),
            );
            let cr = CornerRadius {
                nw: if i == 0 { 12 } else { 0 },
                sw: if i == 0 { 12 } else { 0 },
                ne: if i == steps - 1 { 12 } else { 0 },
                se: if i == steps - 1 { 12 } else { 0 },
            };
            painter.rect_filled(seg, cr, Color32::from_rgb(r, g, b));
        }
    }

    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        sora_font(14.0),
        Color32::WHITE,
    );
    response
}

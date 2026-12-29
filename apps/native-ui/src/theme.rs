//! Pulse Capture Studio Design System — Dark Graphite & Light palettes, Sora/Inter bundled fonts,
//! and custom GPU-painted `egui::Painter` studio controls (circular Record button, live audio
//! waveform, animated status indicator, and shadowed hover-animated buttons).

use std::sync::Arc;

use egui::{
    Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, Frame, Margin, Pos2,
    Rect, Sense, Shadow, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, Visuals,
};

use crate::icons::{Icon, paint_icon};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub raised: Color32,
    pub recessed: Color32,
    pub border: Color32,
    pub primary: Color32,
    pub accent: Color32,
    pub recording: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub is_dark: bool,
}

/// Professional Dark Graphite Studio Palette.
pub const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x0C, 0x0E, 0x13),
    surface: Color32::from_rgb(0x14, 0x17, 0x20),
    raised: Color32::from_rgb(0x1C, 0x20, 0x2C),
    recessed: Color32::from_rgb(0x0E, 0x10, 0x17),
    border: Color32::from_rgb(0x28, 0x2E, 0x3E),
    primary: Color32::from_rgb(0x7C, 0x5C, 0xFF),
    accent: Color32::from_rgb(0x22, 0xD3, 0xEE),
    recording: Color32::from_rgb(0xFF, 0x3B, 0x5C),
    success: Color32::from_rgb(0x34, 0xD3, 0x99),
    warning: Color32::from_rgb(0xF5, 0x9E, 0x0B),
    text: Color32::from_rgb(0xF4, 0xF6, 0xFB),
    muted: Color32::from_rgb(0x94, 0x9E, 0xB5),
    is_dark: true,
};

/// Crisp Light Studio Palette.
pub const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xF2, 0xF4, 0xF8),
    surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    raised: Color32::from_rgb(0xEC, 0xEF, 0xF6),
    recessed: Color32::from_rgb(0xE6, 0xEA, 0xF2),
    border: Color32::from_rgb(0xD4, 0xDB, 0xEA),
    primary: Color32::from_rgb(0x6C, 0x47, 0xFF),
    accent: Color32::from_rgb(0x08, 0x91, 0xB2),
    recording: Color32::from_rgb(0xE1, 0x1D, 0x48),
    success: Color32::from_rgb(0x05, 0x96, 0x69),
    warning: Color32::from_rgb(0xD9, 0x77, 0x06),
    text: Color32::from_rgb(0x0F, 0x17, 0x2A),
    muted: Color32::from_rgb(0x52, 0x60, 0x7A),
    is_dark: false,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordVisualState {
    Idle,
    Recording,
    Paused,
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

    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "Inter".to_owned());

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
    let bytes = include_bytes!("../../../assets/brand/icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_img = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("pulse_logo", color_img, TextureOptions::LINEAR))
}

pub fn apply_visuals(ctx: &egui::Context, dark: bool) -> Palette {
    let p = if dark { DARK } else { LIGHT };
    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.recessed;
    v.faint_bg_color = p.raised;
    v.override_text_color = Some(p.text);
    v.widgets.noninteractive.bg_fill = p.surface;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(10);
    v.widgets.inactive.bg_fill = p.raised;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.corner_radius = CornerRadius::same(10);
    v.widgets.hovered.bg_fill = lerp_color(p.raised, p.border, 0.75);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.hovered.corner_radius = CornerRadius::same(10);
    v.widgets.active.bg_fill = p.primary;
    v.widgets.active.corner_radius = CornerRadius::same(10);
    v.selection.bg_fill = p.primary;
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 110 } else { 36 }),
    };
    ctx.set_visuals(v);
    p
}

/// Studio graphite card frame with subtle elevation shadow.
pub fn card_frame(p: Palette) -> Frame {
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
        .shadow(Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(if p.is_dark { 72 } else { 18 }),
        })
}

/// Recessed studio hero frame with crisp hairline highlight.
pub fn hero_frame(p: Palette, state: RecordVisualState) -> Frame {
    let border_col = match state {
        RecordVisualState::Idle => p.border,
        RecordVisualState::Recording => lerp_color(p.border, p.recording, 0.55),
        RecordVisualState::Paused => lerp_color(p.border, p.warning, 0.55),
    };
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.2, border_col))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(22))
        .shadow(Shadow {
            offset: [0, 6],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(if p.is_dark { 96 } else { 22 }),
        })
}

/// Large premium circular Record button painted purely with `egui::Painter`:
/// - Rich radial red gradient when idle with smooth breathing glow
/// - Stronger animated pulsing crimson glow + expanding radar wave when recording
/// - Smooth transition to warm Amber gradient & glow when paused
/// - Smooth hover scale, press squash, specular rim highlight, and premium tooltip
pub fn circular_record_button(
    ui: &mut Ui,
    state: RecordVisualState,
    time: f64,
    p: Palette,
    tooltip: &str,
) -> egui::Response {
    let slot_size = 110.0;
    let (slot_rect, response) = ui.allocate_exact_size(Vec2::splat(slot_size), Sense::click());
    let ctx = ui.ctx();

    let hover_t = ctx.animate_bool_with_time(
        egui::Id::unique("pulse_rec_btn_hover"),
        response.hovered(),
        0.16,
    );
    let press_t = ctx.animate_bool_with_time(
        egui::Id::unique("pulse_rec_btn_press"),
        response.is_pointer_button_down_on(),
        0.09,
    );
    let rec_t = ctx.animate_bool_with_time(
        egui::Id::unique("pulse_rec_btn_recording"),
        state == RecordVisualState::Recording,
        0.22,
    );
    let pause_t = ctx.animate_bool_with_time(
        egui::Id::unique("pulse_rec_btn_paused"),
        state == RecordVisualState::Paused,
        0.22,
    );

    let painter = ui.painter();
    let center = slot_rect.center();

    // Smooth scale: gentle lift on hover, tactile squash on press
    let scale = 1.0 + hover_t * 0.045 - press_t * 0.065;
    let base_r = 39.0 * scale;

    // Breathing / pulsing phase
    let slow_pulse = ((time * 2.2).sin() * 0.5 + 0.5) as f32;
    let fast_pulse = ((time * 4.2).sin() * 0.5 + 0.5) as f32;
    let pulse = slow_pulse * (1.0 - rec_t) + fast_pulse * rec_t;

    // Color palette smoothly interpolated across Idle -> Recording -> Paused
    let red_hi = Color32::from_rgb(0xFF, 0x6B, 0x86);
    let red_mid = Color32::from_rgb(0xEE, 0x26, 0x4E);
    let red_lo = Color32::from_rgb(0x9E, 0x10, 0x30);

    let amb_hi = Color32::from_rgb(0xFD, 0xD8, 0x5D);
    let amb_mid = Color32::from_rgb(0xF5, 0x9E, 0x0B);
    let amb_lo = Color32::from_rgb(0xA1, 0x52, 0x05);

    let hi = lerp_color(red_hi, amb_hi, pause_t);
    let mid = lerp_color(red_mid, amb_mid, pause_t);
    let lo = lerp_color(red_lo, amb_lo, pause_t);
    let glow_col = lerp_color(p.recording, p.warning, pause_t);

    // 1. Multi-layer ambient pulsing glow (gentle when idle, stronger & wider while recording)
    let glow_strength = (0.28 + 0.14 * slow_pulse) * (1.0 - rec_t)
        + (0.55 + 0.35 * fast_pulse) * rec_t
        + hover_t * 0.18;

    for ring in 0..4 {
        let f = ring as f32 / 3.0;
        let r = base_r + 4.0 + f * (11.0 + rec_t * 6.0) + pulse * (2.5 + rec_t * 2.5);
        let alpha = ((1.0 - f * 0.72) * 58.0 * glow_strength).clamp(0.0, 95.0) as u8;
        painter.circle_filled(center, r, with_alpha(glow_col, alpha));
    }

    // 2. Expanding radar ring while actively recording
    if rec_t > 0.05 {
        let wave = (time * 0.85).fract() as f32;
        let wave_r = base_r + 2.0 + wave * 17.0;
        let wave_a = ((1.0 - wave) * (1.0 - wave) * 145.0 * rec_t) as u8;
        painter.circle_stroke(
            center,
            wave_r,
            Stroke::new(2.0 - wave * 1.0, with_alpha(p.recording, wave_a)),
        );
    }

    // 3. Soft drop shadow directly beneath the circular button
    painter.circle_filled(
        Pos2::new(center.x, center.y + 4.5 - press_t * 2.5),
        base_r + 1.0,
        Color32::from_black_alpha(if p.is_dark { 130 } else { 52 }),
    );

    // 4. Outer metallic studio housing ring
    painter.circle_filled(
        center,
        base_r + 3.0,
        lerp_color(p.raised, glow_col, 0.22 + hover_t * 0.18 + rec_t * 0.2),
    );
    painter.circle_stroke(
        center,
        base_r + 3.0,
        Stroke::new(
            1.2,
            lerp_color(p.border, glow_col, 0.35 + hover_t * 0.35 + rec_t * 0.3),
        ),
    );

    // 5. Concentric radial gradient body (outer deep rim -> vibrant mid -> offset top-left specular)
    const LAYERS: usize = 8;
    for i in 0..LAYERS {
        let t = i as f32 / (LAYERS - 1) as f32;
        let r = base_r * (1.0 - t * 0.62);
        let offset = Vec2::new(-base_r * 0.14 * t, -base_r * 0.18 * t);
        let col = if t < 0.5 {
            lerp_color(lo, mid, t * 2.0)
        } else {
            lerp_color(mid, hi, (t - 0.5) * 2.0)
        };
        let col = if hover_t > 0.01 {
            lerp_color(col, Color32::WHITE, hover_t * 0.08)
        } else {
            col
        };
        painter.circle_filled(center + offset, r, col);
    }

    // Subtle inner specular arc highlight
    painter.circle_stroke(
        center,
        base_r - 0.8,
        Stroke::new(1.0, Color32::from_white_alpha(48)),
    );

    // 6. Center glyph: smoothly morphs between Record Dot (Idle), Stop Square (Recording), Pause Bars (Paused)
    let glyph_col = Color32::from_rgb(0xFF, 0xFF, 0xFF);
    if pause_t > 0.5 {
        let bar_w = 5.2 * scale;
        let bar_h = 18.0 * scale;
        let gap = 5.4 * scale;
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(center.x - gap, center.y), Vec2::new(bar_w, bar_h)),
            CornerRadius::same(2),
            glyph_col,
        );
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(center.x + gap, center.y), Vec2::new(bar_w, bar_h)),
            CornerRadius::same(2),
            glyph_col,
        );
    } else if rec_t > 0.02 {
        // Smooth corner morph from circle (r=12) to rounded Stop square (r=4.5)
        let half = (11.5 - rec_t * 1.0) * scale;
        let cr = ((1.0 - rec_t) * half + rec_t * 4.5).round() as u8;
        painter.rect_filled(
            Rect::from_center_size(center, Vec2::splat(half * 2.0)),
            CornerRadius::same(cr),
            glyph_col,
        );
    } else {
        // Crisp studio record dot with subtle white outer ring
        painter.circle_stroke(
            center,
            15.5 * scale,
            Stroke::new(2.0, Color32::from_white_alpha(190)),
        );
        painter.circle_filled(center, 9.2 * scale, glyph_col);
    }

    response.on_hover_text(tooltip)
}

/// Premium rounded studio button with drop shadow, animated hover tint, vector icon, and tooltip.
#[allow(clippy::too_many_arguments)]
pub fn studio_button(
    ui: &mut Ui,
    id_salt: &str,
    icon: Icon,
    label: &str,
    accent: Color32,
    active: bool,
    min_width: f32,
    height: f32,
    p: Palette,
    tooltip: &str,
) -> egui::Response {
    let text_galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), egui::FontId::proportional(13.0), p.text);
    let desired_w = (text_galley.size().x + 48.0).max(min_width);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(desired_w, height), Sense::click());

    let ctx = ui.ctx();
    let hover_t = ctx.animate_bool_with_time(
        egui::Id::unique(("studio_btn_h", id_salt)),
        response.hovered(),
        0.15,
    );
    let press_t = ctx.animate_bool_with_time(
        egui::Id::unique(("studio_btn_p", id_salt)),
        response.is_pointer_button_down_on(),
        0.08,
    );

    let painter = ui.painter();
    let draw_rect = rect.translate(Vec2::new(0.0, press_t * 1.2));

    // Soft drop shadow
    painter.rect_filled(
        draw_rect.translate(Vec2::new(0.0, 2.5 - press_t * 1.5)),
        CornerRadius::same(11),
        Color32::from_black_alpha(if p.is_dark { 85 } else { 24 }),
    );

    let base_fill = if active {
        lerp_color(p.raised, accent, 0.16)
    } else {
        p.raised
    };
    let fill = lerp_color(base_fill, lerp_color(p.raised, accent, 0.24), hover_t);
    let base_border = if active {
        lerp_color(p.border, accent, 0.72)
    } else {
        p.border
    };
    let border = lerp_color(base_border, accent, hover_t * 0.78);

    painter.rect_filled(draw_rect, CornerRadius::same(11), fill);
    painter.rect_stroke(
        draw_rect,
        CornerRadius::same(11),
        Stroke::new(if active { 1.3 } else { 1.0 }, border),
        StrokeKind::Inside,
    );

    // Subtle 1px top specular highlight inside button
    if p.is_dark {
        painter.line_segment(
            [
                Pos2::new(draw_rect.left() + 10.0, draw_rect.top() + 1.0),
                Pos2::new(draw_rect.right() - 10.0, draw_rect.top() + 1.0),
            ],
            Stroke::new(
                1.0,
                Color32::from_white_alpha((16.0 + hover_t * 14.0) as u8),
            ),
        );
    }

    // Center icon + label cleanly inside draw_rect
    let total_w = 15.0 + 8.0 + text_galley.size().x;
    let start_x = draw_rect.center().x - total_w * 0.5;
    let text_col = if active {
        lerp_color(p.text, accent, 0.25)
    } else {
        p.text
    };
    painter.text(
        Pos2::new(start_x + 23.0, draw_rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        text_col,
    );

    let icon_rect = Rect::from_center_size(
        Pos2::new(start_x + 7.5, draw_rect.center().y),
        Vec2::splat(15.0),
    );
    let mut icon_ui = ui.new_child(egui::UiBuilder::new().max_rect(icon_rect));
    let icon_col = if active {
        accent
    } else {
        lerp_color(p.muted, accent, 0.55 + hover_t * 0.45)
    };
    paint_icon(&mut icon_ui, icon, 15.0, icon_col);

    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// Compact rounded studio icon chip for toolbars (top bar, card headers, modal actions).
#[allow(clippy::too_many_arguments)]
pub fn studio_icon_chip(
    ui: &mut Ui,
    id_salt: &str,
    icon: Icon,
    label: &str,
    accent: Color32,
    active: bool,
    p: Palette,
    tooltip: &str,
) -> bool {
    studio_button(
        ui, id_salt, icon, label, accent, active, 0.0, 32.0, p, tooltip,
    )
    .clicked()
}

/// Animated status pill with pulsing core dot and soft halo (Red = Recording, Amber = Paused,
/// Cyan = Instant Replay Armed, Green = Ready).
pub fn paint_live_status_badge(
    ui: &mut Ui,
    state: RecordVisualState,
    replay_active: bool,
    label: &str,
    time: f64,
    p: Palette,
) {
    let col = match state {
        RecordVisualState::Recording => p.recording,
        RecordVisualState::Paused => p.warning,
        RecordVisualState::Idle if replay_active => p.accent,
        RecordVisualState::Idle => p.success,
    };

    let pulse = match state {
        RecordVisualState::Recording => ((time * 4.5).sin() * 0.5 + 0.5) as f32,
        RecordVisualState::Paused => ((time * 2.0).sin() * 0.5 + 0.5) as f32,
        RecordVisualState::Idle => 0.35,
    };

    let text_galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), sora_font(12.0), col);
    let desired = Vec2::new(text_galley.size().x + 34.0, 28.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, CornerRadius::same(14), with_alpha(col, 24));
    painter.rect_stroke(
        rect,
        CornerRadius::same(14),
        Stroke::new(1.0, with_alpha(col, 95)),
        StrokeKind::Inside,
    );

    let dot_center = Pos2::new(rect.left() + 14.0, rect.center().y);
    painter.circle_filled(
        dot_center,
        4.2 + pulse * 3.4,
        with_alpha(col, (30.0 + pulse * 65.0) as u8),
    );
    painter.circle_filled(dot_center, 4.0, col);

    painter.text(
        Pos2::new(rect.left() + 25.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        sora_font(12.0),
        col,
    );
}

/// Pure-Rust live studio audio waveform meter (32 symmetric vertical bars, zero heap allocations).
pub fn paint_audio_waveform(
    ui: &mut Ui,
    bars: &[f32; 32],
    state: RecordVisualState,
    replay_active: bool,
    meter_available: bool,
    time: f64,
    p: Palette,
) {
    let avail_w = ui.available_width().max(180.0);
    let height = 56.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, height), Sense::hover());
    let painter = ui.painter();

    // Recessed studio meter well
    painter.rect_filled(rect, CornerRadius::same(12), p.recessed);
    painter.rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );

    // Subtle horizontal zero-line
    let mid_y = rect.center().y;
    painter.line_segment(
        [
            Pos2::new(rect.left() + 12.0, mid_y),
            Pos2::new(rect.right() - 12.0, mid_y),
        ],
        Stroke::new(1.0, with_alpha(p.border, 120)),
    );

    let pad_x = 14.0;
    let inner_w = (rect.width() - pad_x * 2.0).max(32.0);
    let count = bars.len();
    let step = inner_w / count as f32;
    let bar_w = (step * 0.56).clamp(2.5, 8.0);
    let max_half_h = (rect.height() * 0.5) - 7.0;

    for (i, &lvl) in bars.iter().enumerate() {
        let x = rect.left() + pad_x + (i as f32 + 0.5) * step;

        let amp = if !meter_available {
            0.0
        } else {
            let phase = (time * 3.0 + i as f64 * 0.35).sin() as f32 * 0.5 + 0.5;
            match state {
                RecordVisualState::Recording => {
                    if lvl > 0.015 {
                        (lvl * (0.85 + 0.15 * phase)).clamp(0.08, 1.0)
                    } else {
                        0.08 + 0.05 * phase
                    }
                }
                RecordVisualState::Paused => 0.10 + 0.04 * phase,
                RecordVisualState::Idle if replay_active => {
                    if lvl > 0.015 {
                        (lvl * 0.85).clamp(0.07, 1.0)
                    } else {
                        0.07 + 0.04 * phase
                    }
                }
                RecordVisualState::Idle => 0.06 + 0.03 * phase,
            }
        };

        let half_h = if !meter_available {
            1.5
        } else {
            (amp * max_half_h).max(2.5)
        };
        let bar_col = if !meter_available {
            with_alpha(p.muted, 65)
        } else {
            match state {
                RecordVisualState::Recording => {
                    if amp > 0.72 {
                        p.recording
                    } else if amp > 0.42 {
                        lerp_color(p.accent, p.recording, (amp - 0.42) / 0.30)
                    } else {
                        p.accent
                    }
                }
                RecordVisualState::Paused => with_alpha(p.warning, 175),
                RecordVisualState::Idle if replay_active => with_alpha(p.accent, 195),
                RecordVisualState::Idle => with_alpha(p.muted, 90),
            }
        };

        let bar_rect = Rect::from_center_size(Pos2::new(x, mid_y), Vec2::new(bar_w, half_h * 2.0));
        painter.rect_filled(bar_rect, CornerRadius::same(3), bar_col);
    }

    // Small unobtrusive corner tag inside the waveform well
    let tag = if !meter_available {
        "AUDIO METER UNAVAILABLE"
    } else {
        match state {
            RecordVisualState::Recording => "LIVE AUDIO",
            RecordVisualState::Paused => "AUDIO PAUSED",
            RecordVisualState::Idle if replay_active => "REPLAY AUDIO",
            RecordVisualState::Idle => "AUDIO MONITOR",
        }
    };
    painter.text(
        Pos2::new(rect.right() - 10.0, rect.top() + 9.0),
        egui::Align2::RIGHT_TOP,
        tag,
        egui::FontId::proportional(9.5),
        with_alpha(p.muted, 175),
    );
}

/// Primary gradient pill button for secondary call-to-actions (e.g., First-Run Launch, Overlay toggle).
pub fn primary_action_button(
    ui: &mut Ui,
    label: &str,
    bg_override: Option<Color32>,
    p: Palette,
) -> egui::Response {
    let desired = Vec2::new(196.0, 42.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    let hover_t = ui.ctx().animate_bool_with_time(
        egui::Id::unique(("primary_act_h", label)),
        response.hovered(),
        0.15,
    );
    let press_t = ui.ctx().animate_bool_with_time(
        egui::Id::unique(("primary_act_p", label)),
        response.is_pointer_button_down_on(),
        0.08,
    );
    let draw_rect = rect.translate(Vec2::new(0.0, press_t * 1.2));
    let painter = ui.painter();

    painter.rect_filled(
        draw_rect.translate(Vec2::new(0.0, 3.0 - press_t * 1.5)),
        CornerRadius::same(12),
        Color32::from_black_alpha(if p.is_dark { 95 } else { 30 }),
    );

    if let Some(c) = bg_override {
        let fill = lerp_color(c, Color32::WHITE, hover_t * 0.10);
        painter.rect_filled(draw_rect, CornerRadius::same(12), fill);
    } else {
        let steps = 20usize;
        let w = draw_rect.width() / steps as f32;
        let boost = 1.0 + hover_t * 0.08;
        for i in 0..steps {
            let t = i as f32 / (steps - 1) as f32;
            let r = ((0x7C as f32 * (1.0 - t) + 0x22 as f32 * t) * boost).min(255.0) as u8;
            let g = ((0x5C as f32 * (1.0 - t) + 0xD3 as f32 * t) * boost).min(255.0) as u8;
            let b = ((0xFF as f32 * (1.0 - t) + 0xEE as f32 * t) * boost).min(255.0) as u8;
            let seg = Rect::from_min_max(
                Pos2::new(draw_rect.left() + i as f32 * w, draw_rect.top()),
                Pos2::new(
                    draw_rect.left() + (i + 1) as f32 * w + 0.6,
                    draw_rect.bottom(),
                ),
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
        draw_rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        sora_font(14.0),
        Color32::WHITE,
    );
    response
}

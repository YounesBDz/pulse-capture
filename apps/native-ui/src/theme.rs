//! Pulse Capture Studio Design System — Midnight Obsidian & Light palettes, Sora/Inter bundled
//! fonts, and custom GPU-painted `egui::Painter` studio controls (circular Record button with
//! orbiting energy arc & ripple, peak-hold live audio waveform, segmented pill bars, animated
//! top ambient bar, and hover-glow shadowed studio buttons).

use std::sync::Arc;

use egui::{
    Color32, ColorImage, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, Frame,
    Margin, Pos2, Rect, Sense, Shadow, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
    Visuals,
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

/// Midnight Obsidian-Indigo Studio Palette (high contrast, deep layered surfaces, vibrant telemetry).
pub const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x09, 0x0B, 0x11),
    surface: Color32::from_rgb(0x11, 0x14, 0x1E),
    raised: Color32::from_rgb(0x18, 0x1D, 0x2B),
    recessed: Color32::from_rgb(0x0B, 0x0D, 0x15),
    border: Color32::from_rgb(0x25, 0x2C, 0x40),
    primary: Color32::from_rgb(0x7C, 0x5C, 0xFF),
    accent: Color32::from_rgb(0x22, 0xD3, 0xEE),
    recording: Color32::from_rgb(0xFF, 0x33, 0x58),
    success: Color32::from_rgb(0x22, 0xC5, 0x5E),
    warning: Color32::from_rgb(0xF5, 0x9E, 0x0B),
    text: Color32::from_rgb(0xF4, 0xF7, 0xFC),
    muted: Color32::from_rgb(0x94, 0xA0, 0xB8),
    is_dark: true,
};

/// Crisp Light Studio Palette (WCAG AA >= 4.5:1 text contrast across every surface).
pub const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xF1, 0xF4, 0xF9),
    surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    raised: Color32::from_rgb(0xE9, 0xEE, 0xF6),
    recessed: Color32::from_rgb(0xE2, 0xE8, 0xF2),
    border: Color32::from_rgb(0xCB, 0xD5, 0xE1),
    primary: Color32::from_rgb(0x6D, 0x28, 0xD9),
    accent: Color32::from_rgb(0x08, 0x91, 0xB2),
    recording: Color32::from_rgb(0xE1, 0x1D, 0x48),
    success: Color32::from_rgb(0x05, 0x96, 0x69),
    warning: Color32::from_rgb(0xD9, 0x77, 0x06),
    text: Color32::from_rgb(0x0F, 0x17, 0x2A),
    muted: Color32::from_rgb(0x47, 0x55, 0x69),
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
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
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
    v.widgets.hovered.bg_fill = lerp_color(p.raised, p.accent, 0.14);
    v.widgets.hovered.bg_stroke = Stroke::new(1.1, lerp_color(p.border, p.accent, 0.7));
    v.widgets.hovered.corner_radius = CornerRadius::same(10);
    v.widgets.active.bg_fill = p.primary;
    v.widgets.active.bg_stroke = Stroke::new(1.2, p.accent);
    v.widgets.active.corner_radius = CornerRadius::same(10);
    v.selection.bg_fill = with_alpha(p.primary, 210);
    v.selection.stroke = Stroke::new(1.2, p.accent);
    v.popup_shadow = Shadow {
        offset: [0, 10],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 145 } else { 40 }),
    };
    ctx.set_visuals(v);
    p
}

/// Studio obsidian card frame with layered elevation shadow.
pub fn card_frame(p: Palette) -> Frame {
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(15))
        .inner_margin(Margin::same(18))
        .shadow(Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(if p.is_dark { 88 } else { 20 }),
        })
}

/// Recessed studio hero frame with state-reactive neon border glow.
pub fn hero_frame(p: Palette, state: RecordVisualState) -> Frame {
    let border_col = match state {
        RecordVisualState::Idle => lerp_color(p.border, p.primary, 0.25),
        RecordVisualState::Recording => lerp_color(p.border, p.recording, 0.72),
        RecordVisualState::Paused => lerp_color(p.border, p.warning, 0.72),
    };
    let shadow_col = match state {
        RecordVisualState::Recording if p.is_dark => with_alpha(p.recording, 36),
        RecordVisualState::Paused if p.is_dark => with_alpha(p.warning, 30),
        _ => Color32::from_black_alpha(if p.is_dark { 115 } else { 24 }),
    };
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.3, border_col))
        .corner_radius(CornerRadius::same(18))
        .inner_margin(Margin::same(22))
        .shadow(Shadow {
            offset: [0, 8],
            blur: 26,
            spread: 0,
            color: shadow_col,
        })
}

/// Paints a sleek 2px ambient status gradient hairline across the bottom edge of the top bar.
pub fn paint_top_ambient_bar(
    painter: &egui::Painter,
    rect: Rect,
    state: RecordVisualState,
    replay_active: bool,
    time: f64,
    p: Palette,
) {
    let y = rect.bottom() - 1.5;
    let (left_col, right_col, alpha_mul) = match state {
        RecordVisualState::Recording => {
            let pulse = ((time * 4.5).sin() * 0.5 + 0.5) as f32;
            (p.recording, p.warning, 0.65 + pulse * 0.35)
        }
        RecordVisualState::Paused => (p.warning, p.primary, 0.75),
        RecordVisualState::Idle if replay_active => (p.primary, p.accent, 0.75),
        RecordVisualState::Idle => (p.primary, p.accent, 0.35),
    };
    let segments = 24usize;
    let w = rect.width() / segments as f32;
    for i in 0..segments {
        let t = i as f32 / (segments - 1) as f32;
        let edge_fade = (1.0 - (t * 2.0 - 1.0).abs().powf(1.8)).clamp(0.15, 1.0);
        let col = with_alpha(
            lerp_color(left_col, right_col, t),
            (255.0 * alpha_mul * edge_fade) as u8,
        );
        let x0 = rect.left() + i as f32 * w;
        painter.line_segment([Pos2::new(x0, y), Pos2::new(x0 + w + 0.5, y)], Stroke::new(2.0, col));
    }
}

/// Large premium circular Record button painted purely with `egui::Painter`:
/// - Rich radial crimson gradient with breathing halo when idle
/// - Stronger animated pulsing crimson glow + expanding radar wave + orbiting specular arc while recording
/// - Smooth morph to warm Amber gradient & Pause bars when paused
/// - Tactile click ripple ring, smooth hover lift, press squash, and pointer cursor
pub fn circular_record_button(
    ui: &mut Ui,
    state: RecordVisualState,
    time: f64,
    p: Palette,
    tooltip: &str,
) -> egui::Response {
    let slot_size = 114.0;
    let (slot_rect, response) = ui.allocate_exact_size(Vec2::splat(slot_size), Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let ctx = ui.ctx();

    let ripple_id = egui::Id::unique("pulse_rec_btn_ripple_t");
    if response.clicked() {
        ctx.data_mut(|d| d.insert_temp(ripple_id, time));
    }
    let last_click_t: Option<f64> = ctx.data(|d| d.get_temp(ripple_id));

    let hover_t = ctx.animate_bool_with_time(
        egui::Id::unique("pulse_rec_btn_hover"),
        response.hovered(),
        0.16,
    );
    let press_t = ctx.animate_bool_with_time(
        egui::Id::unique("pulse_rec_btn_press"),
        response.is_pointer_button_down_on(),
        0.08,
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

    // Smooth scale: subtle lift on hover, tactile squash on press
    let scale = 1.0 + hover_t * 0.055 - press_t * 0.075;
    let base_r = 40.0 * scale;

    // Breathing / pulsing phase
    let slow_pulse = ((time * 2.2).sin() * 0.5 + 0.5) as f32;
    let fast_pulse = ((time * 4.4).sin() * 0.5 + 0.5) as f32;
    let pulse = slow_pulse * (1.0 - rec_t) + fast_pulse * rec_t;

    // Color palette smoothly interpolated across Idle -> Recording -> Paused
    let red_hi = Color32::from_rgb(0xFF, 0x73, 0x8F);
    let red_mid = Color32::from_rgb(0xF0, 0x24, 0x4E);
    let red_lo = Color32::from_rgb(0x98, 0x0E, 0x2E);

    let amb_hi = Color32::from_rgb(0xFD, 0xDC, 0x69);
    let amb_mid = Color32::from_rgb(0xF5, 0x9E, 0x0B);
    let amb_lo = Color32::from_rgb(0x9A, 0x4D, 0x04);

    let hi = lerp_color(red_hi, amb_hi, pause_t);
    let mid = lerp_color(red_mid, amb_mid, pause_t);
    let lo = lerp_color(red_lo, amb_lo, pause_t);
    let glow_col = lerp_color(p.recording, p.warning, pause_t);

    // 1. Multi-layer ambient pulsing glow
    let glow_strength = (0.30 + 0.16 * slow_pulse) * (1.0 - rec_t)
        + (0.58 + 0.36 * fast_pulse) * rec_t
        + hover_t * 0.24;

    for ring in 0..4 {
        let f = ring as f32 / 3.0;
        let r = base_r + 4.0 + f * (12.0 + rec_t * 6.0) + pulse * (2.5 + rec_t * 2.5);
        let alpha = ((1.0 - f * 0.72) * 62.0 * glow_strength).clamp(0.0, 105.0) as u8;
        painter.circle_filled(center, r, with_alpha(glow_col, alpha));
    }

    // 2. Expanding radar ring while actively recording
    if rec_t > 0.05 {
        let wave = (time * 0.90).fract() as f32;
        let wave_r = base_r + 2.0 + wave * 18.0;
        let wave_a = ((1.0 - wave) * (1.0 - wave) * 155.0 * rec_t) as u8;
        painter.circle_stroke(
            center,
            wave_r,
            Stroke::new(2.2 - wave * 1.1, with_alpha(p.recording, wave_a)),
        );
    }

    // 2b. Tactile click ripple burst (320ms smooth decay)
    if let Some(ct) = last_click_t {
        let dt = (time - ct) as f32;
        if (0.0..0.32).contains(&dt) {
            let frac = dt / 0.32;
            let ease = 1.0 - (1.0 - frac).powi(3);
            let rr = base_r + 2.0 + ease * 19.0;
            let ra = ((1.0 - frac) * 180.0) as u8;
            painter.circle_stroke(
                center,
                rr,
                Stroke::new(2.4 * (1.0 - frac * 0.6), with_alpha(Color32::WHITE, ra)),
            );
            ctx.request_repaint();
        }
    }

    // 3. Soft elevation shadow directly beneath button
    painter.circle_filled(
        Pos2::new(center.x, center.y + 5.0 - press_t * 3.0),
        base_r + 1.5,
        Color32::from_black_alpha(if p.is_dark { 145 } else { 54 }),
    );

    // 4. Outer metallic studio housing ring
    painter.circle_filled(
        center,
        base_r + 3.2,
        lerp_color(p.raised, glow_col, 0.24 + hover_t * 0.20 + rec_t * 0.22),
    );
    painter.circle_stroke(
        center,
        base_r + 3.2,
        Stroke::new(
            1.3,
            lerp_color(p.border, glow_col, 0.40 + hover_t * 0.35 + rec_t * 0.30),
        ),
    );

    // 4b. Orbiting energy arc around the housing ring while recording
    if rec_t > 0.05 {
        let base_angle = (time * 2.6) as f32;
        let arc_r = base_r + 3.2;
        let pts: Vec<Pos2> = (0..14)
            .map(|i| {
                let a = base_angle + (i as f32 / 13.0) * 1.15;
                Pos2::new(center.x + a.cos() * arc_r, center.y + a.sin() * arc_r)
            })
            .collect();
        painter.add(egui::Shape::line(
            pts,
            Stroke::new(2.2, with_alpha(Color32::WHITE, (185.0 * rec_t) as u8)),
        ));
    }

    // 5. Concentric radial gradient body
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
            lerp_color(col, Color32::WHITE, hover_t * 0.10)
        } else {
            col
        };
        painter.circle_filled(center + offset, r, col);
    }

    // Specular inner rim highlight
    painter.circle_stroke(
        center,
        base_r - 0.8,
        Stroke::new(1.1, Color32::from_white_alpha((54.0 + hover_t * 28.0) as u8)),
    );

    // 6. Center glyph morph (Record Dot <-> Stop Square <-> Pause Bars)
    let glyph_col = Color32::from_rgb(0xFF, 0xFF, 0xFF);
    if pause_t > 0.5 {
        let bar_w = 5.4 * scale;
        let bar_h = 18.5 * scale;
        let gap = 5.5 * scale;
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
        let half = (11.5 - rec_t * 1.0) * scale;
        let cr = ((1.0 - rec_t) * half + rec_t * 4.5).round() as u8;
        painter.rect_filled(
            Rect::from_center_size(center, Vec2::splat(half * 2.0)),
            CornerRadius::same(cr),
            glyph_col,
        );
    } else {
        painter.circle_stroke(
            center,
            15.8 * scale,
            Stroke::new(2.0, Color32::from_white_alpha(200)),
        );
        painter.circle_filled(center, 9.4 * scale, glyph_col);
    }

    response.on_hover_text(tooltip)
}

/// Premium rounded studio button with outer hover glow, drop shadow, specular highlight,
/// click flash feedback, vector icon, pointer cursor, and tooltip.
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
    let text_galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::FontId::proportional(13.0),
        p.text,
    );
    let desired_w = (text_galley.size().x + 48.0).max(min_width);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(desired_w, height), Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let ctx = ui.ctx();
    let time = ctx.input(|i| i.time);
    let flash_id = egui::Id::unique(("studio_btn_flash", id_salt));
    if response.clicked() {
        ctx.data_mut(|d| d.insert_temp(flash_id, time));
    }
    let last_click_t: Option<f64> = ctx.data(|d| d.get_temp(flash_id));

    let hover_t = ctx.animate_bool_with_time(
        egui::Id::unique(("studio_btn_h", id_salt)),
        response.hovered(),
        0.14,
    );
    let press_t = ctx.animate_bool_with_time(
        egui::Id::unique(("studio_btn_p", id_salt)),
        response.is_pointer_button_down_on(),
        0.07,
    );

    let painter = ui.painter();
    let lift_y = -hover_t * 0.8 + press_t * 1.8;
    let draw_rect = rect.translate(Vec2::new(0.0, lift_y));

    // Soft ambient neon bloom on hover / active
    let glow_t = (hover_t * 0.85 + if active { 0.45 } else { 0.0 }).min(1.0);
    if glow_t > 0.02 && p.is_dark {
        painter.rect_filled(
            draw_rect.expand(2.5),
            CornerRadius::same(13),
            with_alpha(accent, (26.0 * glow_t) as u8),
        );
    }

    // Soft drop shadow
    painter.rect_filled(
        draw_rect.translate(Vec2::new(0.0, 2.8 - press_t * 1.8)),
        CornerRadius::same(11),
        Color32::from_black_alpha(if p.is_dark { 96 } else { 24 }),
    );

    let base_fill = if active {
        lerp_color(p.raised, accent, 0.19)
    } else {
        p.raised
    };
    let fill = lerp_color(base_fill, lerp_color(p.raised, accent, 0.28), hover_t);
    let base_border = if active {
        lerp_color(p.border, accent, 0.78)
    } else {
        p.border
    };
    let border = lerp_color(base_border, accent, hover_t * 0.85);

    painter.rect_filled(draw_rect, CornerRadius::same(11), fill);
    painter.rect_stroke(
        draw_rect,
        CornerRadius::same(11),
        Stroke::new(if active || hover_t > 0.2 { 1.3 } else { 1.0 }, border),
        StrokeKind::Inside,
    );

    // Subtle 1px top specular highlight
    if p.is_dark {
        painter.line_segment(
            [
                Pos2::new(draw_rect.left() + 10.0, draw_rect.top() + 1.0),
                Pos2::new(draw_rect.right() - 10.0, draw_rect.top() + 1.0),
            ],
            Stroke::new(1.0, Color32::from_white_alpha((18.0 + hover_t * 24.0) as u8)),
        );
    }

    // Tactile click flash ring (220ms decay)
    if let Some(ct) = last_click_t {
        let dt = (time - ct) as f32;
        if (0.0..0.22).contains(&dt) {
            let f = 1.0 - dt / 0.22;
            painter.rect_stroke(
                draw_rect.expand((1.0 - f) * 3.0),
                CornerRadius::same(12),
                Stroke::new(1.8 * f, with_alpha(accent, (175.0 * f) as u8)),
                StrokeKind::Outside,
            );
            ctx.request_repaint();
        }
    }

    // Center icon + label cleanly inside draw_rect
    let total_w = 15.0 + 8.0 + text_galley.size().x;
    let start_x = draw_rect.center().x - total_w * 0.5;
    let text_col = if active {
        lerp_color(p.text, accent, 0.22)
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
    studio_button(ui, id_salt, icon, label, accent, active, 0.0, 32.0, p, tooltip).clicked()
}

/// Smooth GPU-painted segmented pill selector (replaces plain text links for tabs & mode switches).
/// Returns `Some(new_index)` when the user clicks a different option.
pub fn segmented_pill_bar(
    ui: &mut Ui,
    id_salt: &str,
    labels: &[&str],
    selected: usize,
    accent: Color32,
    p: Palette,
) -> Option<usize> {
    if labels.is_empty() {
        return None;
    }
    let mut clicked_idx = None;
    let ctx = ui.ctx().clone();

    Frame::new()
        .fill(p.recessed)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(11))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (i, &lbl) in labels.iter().enumerate() {
                    let is_sel = i == selected;
                    let galley = ui.painter().layout_no_wrap(
                        lbl.to_owned(),
                        egui::FontId::proportional(12.5),
                        p.text,
                    );
                    let w = (galley.size().x + 24.0).max(66.0);
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
                    if resp.hovered() {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let sel_t = ctx.animate_bool_with_time(
                        egui::Id::unique(("seg_sel", id_salt, i)),
                        is_sel,
                        0.16,
                    );
                    let hov_t = ctx.animate_bool_with_time(
                        egui::Id::unique(("seg_hov", id_salt, i)),
                        resp.hovered() && !is_sel,
                        0.12,
                    );
                    let painter = ui.painter();

                    if sel_t > 0.01 {
                        let fill = lerp_color(p.raised, accent, 0.22 * sel_t);
                        painter.rect_filled(
                            rect,
                            CornerRadius::same(8),
                            with_alpha(fill, (255.0 * sel_t) as u8),
                        );
                        painter.rect_stroke(
                            rect,
                            CornerRadius::same(8),
                            Stroke::new(1.0, with_alpha(accent, (155.0 * sel_t) as u8)),
                            StrokeKind::Inside,
                        );
                    } else if hov_t > 0.01 {
                        painter.rect_filled(
                            rect,
                            CornerRadius::same(8),
                            with_alpha(p.raised, (165.0 * hov_t) as u8),
                        );
                    }

                    let text_col = if is_sel {
                        p.text
                    } else {
                        lerp_color(p.muted, p.text, hov_t * 0.75)
                    };
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        lbl,
                        egui::FontId::proportional(12.5),
                        text_col,
                    );

                    if resp.clicked() && !is_sel {
                        clicked_idx = Some(i);
                    }
                }
            });
        });

    clicked_idx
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

    let text_galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        sora_font(12.0),
        col,
    );
    let desired = Vec2::new(text_galley.size().x + 34.0, 28.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, CornerRadius::same(14), with_alpha(col, 26));
    painter.rect_stroke(
        rect,
        CornerRadius::same(14),
        Stroke::new(1.0, with_alpha(col, 110)),
        StrokeKind::Inside,
    );

    let dot_center = Pos2::new(rect.left() + 14.0, rect.center().y);
    painter.circle_filled(
        dot_center,
        4.2 + pulse * 3.6,
        with_alpha(col, (34.0 + pulse * 70.0) as u8),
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

/// Pure-Rust live studio audio waveform meter (32 symmetric vertical bars + floating peak-hold
/// caps + color-graded energy bars, zero heap allocations).
pub fn paint_audio_waveform(
    ui: &mut Ui,
    bars: &[f32; 32],
    peaks: &[f32; 32],
    state: RecordVisualState,
    replay_active: bool,
    time: f64,
    p: Palette,
) {
    let avail_w = ui.available_width().max(180.0);
    let height = 60.0;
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
        Stroke::new(1.0, with_alpha(p.border, 110)),
    );

    let pad_x = 14.0;
    let inner_w = (rect.width() - pad_x * 2.0).max(32.0);
    let count = bars.len();
    let step = inner_w / count as f32;
    let bar_w = (step * 0.56).clamp(2.5, 8.0);
    let max_half_h = (rect.height() * 0.5) - 8.0;

    for (i, &lvl) in bars.iter().enumerate() {
        let x = rect.left() + pad_x + (i as f32 + 0.5) * step;

        let phase = (time * 3.0 + i as f64 * 0.35).sin() as f32 * 0.5 + 0.5;
        let amp = match state {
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
        };

        let half_h = (amp * max_half_h).max(2.5);
        let bar_col = match state {
            RecordVisualState::Recording => {
                if amp > 0.72 {
                    p.recording
                } else if amp > 0.42 {
                    lerp_color(p.primary, p.recording, (amp - 0.42) / 0.30)
                } else {
                    lerp_color(p.accent, p.primary, amp / 0.42)
                }
            }
            RecordVisualState::Paused => with_alpha(p.warning, 185),
            RecordVisualState::Idle if replay_active => {
                lerp_color(p.accent, p.primary, (i as f32 / count as f32) * 0.5)
            }
            RecordVisualState::Idle => with_alpha(p.muted, 95),
        };

        // Subtle vertical bloom behind active bars
        if (state == RecordVisualState::Recording || replay_active) && amp > 0.25 && p.is_dark {
            painter.rect_filled(
                Rect::from_center_size(
                    Pos2::new(x, mid_y),
                    Vec2::new(bar_w + 3.0, half_h * 2.0 + 2.0),
                ),
                CornerRadius::same(4),
                with_alpha(bar_col, 32),
            );
        }

        let bar_rect = Rect::from_center_size(Pos2::new(x, mid_y), Vec2::new(bar_w, half_h * 2.0));
        painter.rect_filled(bar_rect, CornerRadius::same(3), bar_col);

        // Floating studio peak-hold caps (top & bottom symmetric)
        let pk = peaks[i].max(amp);
        if pk > 0.16 && (state == RecordVisualState::Recording || replay_active) {
            let pk_y_off = (pk * max_half_h + 2.5).min(max_half_h + 3.0);
            let cap_col = with_alpha(Color32::WHITE, 175);
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(x, mid_y - pk_y_off), Vec2::new(bar_w, 2.0)),
                CornerRadius::same(1),
                cap_col,
            );
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(x, mid_y + pk_y_off), Vec2::new(bar_w, 2.0)),
                CornerRadius::same(1),
                cap_col,
            );
        }
    }

    let tag = match state {
        RecordVisualState::Recording => "LIVE AUDIO",
        RecordVisualState::Paused => "AUDIO PAUSED",
        RecordVisualState::Idle if replay_active => "REPLAY AUDIO",
        RecordVisualState::Idle => "AUDIO MONITOR",
    };
    painter.text(
        Pos2::new(rect.right() - 10.0, rect.top() + 9.0),
        egui::Align2::RIGHT_TOP,
        tag,
        egui::FontId::proportional(9.5),
        with_alpha(p.muted, 185),
    );
}

/// Primary gradient pill button with animated specular sheen sweep on hover & pointer cursor.
pub fn primary_action_button(
    ui: &mut Ui,
    label: &str,
    bg_override: Option<Color32>,
    p: Palette,
) -> egui::Response {
    let desired = Vec2::new(204.0, 42.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let ctx = ui.ctx();
    let hover_t = ctx.animate_bool_with_time(
        egui::Id::unique(("primary_act_h", label)),
        response.hovered(),
        0.16,
    );
    let press_t = ctx.animate_bool_with_time(
        egui::Id::unique(("primary_act_p", label)),
        response.is_pointer_button_down_on(),
        0.08,
    );
    let draw_rect = rect.translate(Vec2::new(0.0, -hover_t * 0.8 + press_t * 1.8));
    let painter = ui.painter();

    // Neon outer glow on hover
    if hover_t > 0.02 && p.is_dark {
        painter.rect_filled(
            draw_rect.expand(3.0),
            CornerRadius::same(14),
            with_alpha(p.accent, (36.0 * hover_t) as u8),
        );
    }

    painter.rect_filled(
        draw_rect.translate(Vec2::new(0.0, 3.2 - press_t * 1.8)),
        CornerRadius::same(12),
        Color32::from_black_alpha(if p.is_dark { 110 } else { 30 }),
    );

    if let Some(c) = bg_override {
        let fill = lerp_color(c, Color32::WHITE, hover_t * 0.12);
        painter.rect_filled(draw_rect, CornerRadius::same(12), fill);
    } else {
        let steps = 20usize;
        let w = draw_rect.width() / steps as f32;
        let boost = 1.0 + hover_t * 0.10;
        for i in 0..steps {
            let t = i as f32 / (steps - 1) as f32;
            let r = ((0x7C as f32 * (1.0 - t) + 0x22 as f32 * t) * boost).min(255.0) as u8;
            let g = ((0x5C as f32 * (1.0 - t) + 0xD3 as f32 * t) * boost).min(255.0) as u8;
            let b = ((0xFF as f32 * (1.0 - t) + 0xEE as f32 * t) * boost).min(255.0) as u8;
            let seg = Rect::from_min_max(
                Pos2::new(draw_rect.left() + i as f32 * w, draw_rect.top()),
                Pos2::new(draw_rect.left() + (i + 1) as f32 * w + 0.6, draw_rect.bottom()),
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

    // Animated light sheen sweep while hovered
    if hover_t > 0.05 {
        let sweep = (ctx.input(|i| i.time) * 1.1).fract() as f32;
        let sheen_x = draw_rect.left() - 24.0 + sweep * (draw_rect.width() + 48.0);
        let sheen_rect = Rect::from_center_size(
            Pos2::new(sheen_x, draw_rect.center().y),
            Vec2::new(26.0, draw_rect.height() - 4.0),
        )
        .intersect(draw_rect);
        if sheen_rect.width() > 1.0 {
            painter.rect_filled(
                sheen_rect,
                CornerRadius::same(8),
                Color32::from_white_alpha((32.0 * hover_t) as u8),
            );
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

//! Reusable GPU-painted studio buttons, toggles, segmented tabs, and status badges.

use egui::{
    Color32, CornerRadius, CursorIcon, Frame, Margin, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};

use crate::icons::{Icon, paint_icon};
use crate::theme::gradients::{
    GRAD_BRAND_VIOLET, GRAD_CYBER_CYAN, GRAD_RECORDING_RED, GRAD_SUCCESS_GREEN, GradientSpec,
    paint_button_gradient, paint_radial_glow, paint_rounded_gradient,
};
use crate::theme::{Palette, RecordVisualState, lerp_color, sora, spacing, with_alpha};

fn gradient_for_accent(accent: Color32, p: Palette) -> GradientSpec {
    if accent == p.accent {
        GRAD_CYBER_CYAN
    } else if accent == p.success {
        GRAD_SUCCESS_GREEN
    } else if accent == p.recording || accent == p.error {
        GRAD_RECORDING_RED
    } else if accent == p.primary && p.is_dark {
        GRAD_BRAND_VIOLET
    } else {
        GradientSpec::two(
            135.0,
            lerp_color(accent, Color32::BLACK, 0.14),
            lerp_color(accent, Color32::WHITE, 0.14),
        )
    }
}

/// Primary violet-accented action button with clean hover/press feedback and pointer cursor.
#[allow(clippy::too_many_arguments)]
pub fn primary_button(
    ui: &mut Ui,
    id_salt: &str,
    icon: Option<Icon>,
    label: &str,
    accent: Color32,
    height: f32,
    p: Palette,
    tooltip: &str,
) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), sora(13.0), Color32::WHITE);
    let icon_pad = if icon.is_some() { 22.0 } else { 0.0 };
    let desired_w = (galley.size().x + icon_pad + 28.0).max(96.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(desired_w, height), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let ctx = ui.ctx();
    let hov =
        ctx.animate_bool_with_time(egui::Id::unique(("pbtn_h", id_salt)), resp.hovered(), 0.14);
    let prs = ctx.animate_bool_with_time(
        egui::Id::unique(("pbtn_p", id_salt)),
        resp.is_pointer_button_down_on(),
        0.07,
    );
    let draw = rect.translate(Vec2::new(0.0, prs * 1.2));
    let painter = ui.painter();

    if hov > 0.02 && p.is_dark {
        painter.rect_filled(
            draw.expand(2.5),
            CornerRadius::same(spacing::RADIUS_BTN + 2),
            with_alpha(accent, (36.0 * hov) as u8),
        );
    }

    let grad = gradient_for_accent(accent, p);
    paint_button_gradient(painter, draw, spacing::RADIUS_BTN as f32, grad, hov, prs);

    let total_w = galley.size().x + icon_pad;
    let start_x = draw.center().x - total_w * 0.5;
    if let Some(ico) = icon {
        let ir =
            Rect::from_center_size(Pos2::new(start_x + 7.5, draw.center().y), Vec2::splat(15.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ir));
        paint_icon(&mut child, ico, 15.0, Color32::WHITE);
    }
    ui.painter().text(
        Pos2::new(start_x + icon_pad, draw.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        sora(13.0),
        Color32::WHITE,
    );

    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

/// Elevated secondary studio button with subtle border highlight, icon, active tint, and tooltip.
#[allow(clippy::too_many_arguments)]
pub fn secondary_button(
    ui: &mut Ui,
    id_salt: &str,
    icon: Option<Icon>,
    label: &str,
    accent: Color32,
    active: bool,
    height: f32,
    p: Palette,
    tooltip: &str,
) -> Response {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), egui::FontId::proportional(13.0), p.text);
    let icon_pad = if icon.is_some() { 22.0 } else { 0.0 };
    let desired_w = (galley.size().x + icon_pad + 24.0).max(40.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(desired_w, height), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let ctx = ui.ctx();
    let hov =
        ctx.animate_bool_with_time(egui::Id::unique(("sbtn_h", id_salt)), resp.hovered(), 0.14);
    let prs = ctx.animate_bool_with_time(
        egui::Id::unique(("sbtn_p", id_salt)),
        resp.is_pointer_button_down_on(),
        0.07,
    );
    let draw = rect.translate(Vec2::new(0.0, prs * 1.0));
    let painter = ui.painter();

    let base_fill = if active {
        lerp_color(p.elevated, accent, 0.18)
    } else {
        p.elevated
    };
    let fill = lerp_color(base_fill, lerp_color(p.elevated, accent, 0.25), hov);
    let base_border = if active {
        lerp_color(p.border, accent, 0.72)
    } else {
        p.border
    };
    let border = lerp_color(base_border, accent, hov * 0.65);

    painter.rect_filled(draw, CornerRadius::same(spacing::RADIUS_SM + 2), fill);
    painter.rect_stroke(
        draw,
        CornerRadius::same(spacing::RADIUS_SM + 2),
        Stroke::new(if active { 1.2 } else { 1.0 }, border),
        StrokeKind::Inside,
    );

    let total_w = galley.size().x + icon_pad;
    let start_x = draw.center().x - total_w * 0.5;
    if let Some(ico) = icon {
        let ir =
            Rect::from_center_size(Pos2::new(start_x + 7.5, draw.center().y), Vec2::splat(14.5));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ir));
        let ic = if active {
            accent
        } else {
            lerp_color(p.muted, accent, 0.5 + hov * 0.5)
        };
        paint_icon(&mut child, ico, 14.5, ic);
    }
    ui.painter().text(
        Pos2::new(start_x + icon_pad, draw.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        if active {
            lerp_color(p.text, accent, 0.18)
        } else {
            p.text
        },
    );

    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

/// Compact square icon-only button with hover tint and tooltip.
#[allow(clippy::too_many_arguments)]
pub fn icon_button(
    ui: &mut Ui,
    id_salt: &str,
    icon: Icon,
    accent: Color32,
    active: bool,
    size: f32,
    p: Palette,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let hov = ui.ctx().animate_bool_with_time(
        egui::Id::unique(("ibtn_h", id_salt)),
        resp.hovered(),
        0.13,
    );
    let painter = ui.painter();
    let fill = if active {
        lerp_color(p.elevated, accent, 0.20)
    } else if hov > 0.01 {
        lerp_color(p.elevated, accent, 0.12 * hov)
    } else {
        p.elevated
    };
    let border = if active {
        lerp_color(p.border, accent, 0.7)
    } else {
        lerp_color(p.border, accent, hov * 0.55)
    };
    painter.rect_filled(rect, CornerRadius::same(spacing::RADIUS_SM + 2), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(spacing::RADIUS_SM + 2),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let ir = Rect::from_center_size(rect.center(), Vec2::splat(15.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ir));
    let ic = if active {
        accent
    } else {
        lerp_color(p.muted, p.text, hov * 0.85)
    };
    paint_icon(&mut child, icon, 15.0, ic);

    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

/// Large circular Record button with breathing idle halo, pulsing red radar when recording,
/// warm amber state when paused, and smooth morphing center glyph.
pub fn circular_record_button(
    ui: &mut Ui,
    state: RecordVisualState,
    time: f64,
    p: Palette,
    tooltip: &str,
) -> Response {
    let slot_size = 96.0;
    let (slot_rect, resp) = ui.allocate_exact_size(Vec2::splat(slot_size), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let ctx = ui.ctx();
    let hov = ctx.animate_bool_with_time(egui::Id::unique("rec_circle_h"), resp.hovered(), 0.15);
    let prs = ctx.animate_bool_with_time(
        egui::Id::unique("rec_circle_p"),
        resp.is_pointer_button_down_on(),
        0.08,
    );
    let rec_t = ctx.animate_bool_with_time(
        egui::Id::unique("rec_circle_r"),
        state == RecordVisualState::Recording,
        0.20,
    );
    let pause_t = ctx.animate_bool_with_time(
        egui::Id::unique("rec_circle_pa"),
        state == RecordVisualState::Paused,
        0.20,
    );

    let painter = ui.painter();
    let c = slot_rect.center();
    let scale = 1.0 + hov * 0.045 - prs * 0.065;
    let r = 34.0 * scale;

    let slow = ((time * 2.0).sin() * 0.5 + 0.5) as f32;
    let fast = ((time * 4.2).sin() * 0.5 + 0.5) as f32;
    let pulse = slow * (1.0 - rec_t) + fast * rec_t;

    let base_col = lerp_color(p.recording, p.warning, pause_t);
    let hi_col = lerp_color(base_col, Color32::WHITE, 0.22);
    let lo_col = lerp_color(base_col, Color32::BLACK, 0.28);

    // Smooth GPU radial glow halo (single mesh, zero blur overhead)
    let glow_a = ((42.0 + pulse * 44.0 + hov * 24.0) * (0.65 + rec_t * 0.55)).min(130.0) as u8;
    paint_radial_glow(
        painter,
        c,
        r + 14.0 + pulse * 4.0,
        with_alpha(base_col, glow_a),
    );

    if rec_t > 0.05 {
        let wave = (time * 0.85).fract() as f32;
        let wr = r + 2.0 + wave * 14.0;
        let wa = ((1.0 - wave).powi(2) * 130.0 * rec_t) as u8;
        painter.circle_stroke(c, wr, Stroke::new(1.8, with_alpha(p.recording, wa)));
    }

    // Outer metallic ring
    painter.circle_filled(c, r + 2.5, p.elevated);
    painter.circle_stroke(
        c,
        r + 2.5,
        Stroke::new(1.2, lerp_color(p.border, base_col, 0.45 + hov * 0.4)),
    );

    // Smooth MIDNIGHT PULSE circular recording gradient mesh
    let body_grad = if pause_t > 0.5 {
        GradientSpec::two(135.0, lerp_color(p.warning, Color32::BLACK, 0.2), p.warning)
    } else {
        GRAD_RECORDING_RED
    };
    let body_rect = Rect::from_center_size(c, Vec2::splat(r * 2.0));
    paint_rounded_gradient(painter, body_rect, r, body_grad.adjusted(hov * 0.08));
    let _ = (hi_col, lo_col);

    // Center glyph morph
    if pause_t > 0.5 {
        let bw = 4.6 * scale;
        let bh = 16.0 * scale;
        let gap = 4.8 * scale;
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(c.x - gap, c.y), Vec2::new(bw, bh)),
            CornerRadius::same(2),
            Color32::WHITE,
        );
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(c.x + gap, c.y), Vec2::new(bw, bh)),
            CornerRadius::same(2),
            Color32::WHITE,
        );
    } else if rec_t > 0.02 {
        let half = (10.0 - rec_t * 0.8) * scale;
        let cr = ((1.0 - rec_t) * half + rec_t * 4.0).round() as u8;
        painter.rect_filled(
            Rect::from_center_size(c, Vec2::splat(half * 2.0)),
            CornerRadius::same(cr),
            Color32::WHITE,
        );
    } else {
        painter.circle_stroke(
            c,
            13.5 * scale,
            Stroke::new(1.8, Color32::from_white_alpha(190)),
        );
        painter.circle_filled(c, 8.0 * scale, Color32::WHITE);
    }

    resp.on_hover_text(tooltip)
}

/// Clean recessed segmented pill selector. Returns `Some(new_idx)` when changed.
pub fn segmented_tabs(
    ui: &mut Ui,
    id_salt: &str,
    labels: &[&str],
    selected: usize,
    accent: Color32,
    p: Palette,
) -> Option<usize> {
    let mut changed = None;
    let ctx = ui.ctx().clone();
    Frame::new()
        .fill(p.recessed)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(spacing::RADIUS_MD))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (i, &lbl) in labels.iter().enumerate() {
                    let is_sel = i == selected;
                    let g = ui.painter().layout_no_wrap(
                        lbl.to_owned(),
                        egui::FontId::proportional(12.5),
                        p.text,
                    );
                    let w = (g.size().x + 22.0).max(58.0);
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
                    if resp.hovered() {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let sel_t = ctx.animate_bool_with_time(
                        egui::Id::unique(("segtab_s", id_salt, i)),
                        is_sel,
                        0.14,
                    );
                    let hov_t = ctx.animate_bool_with_time(
                        egui::Id::unique(("segtab_h", id_salt, i)),
                        resp.hovered() && !is_sel,
                        0.11,
                    );
                    let painter = ui.painter();
                    if sel_t > 0.01 {
                        let fill = lerp_color(p.elevated, accent, 0.22 * sel_t);
                        painter.rect_filled(
                            rect,
                            CornerRadius::same(spacing::RADIUS_SM + 1),
                            with_alpha(fill, (255.0 * sel_t) as u8),
                        );
                        painter.rect_stroke(
                            rect,
                            CornerRadius::same(spacing::RADIUS_SM + 1),
                            Stroke::new(1.0, with_alpha(accent, (135.0 * sel_t) as u8)),
                            StrokeKind::Inside,
                        );
                    } else if hov_t > 0.01 {
                        painter.rect_filled(
                            rect,
                            CornerRadius::same(spacing::RADIUS_SM + 1),
                            with_alpha(p.elevated, (145.0 * hov_t) as u8),
                        );
                    }
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        lbl,
                        egui::FontId::proportional(12.5),
                        if is_sel {
                            p.text
                        } else {
                            lerp_color(p.muted, p.text, hov_t * 0.75)
                        },
                    );
                    if resp.clicked() && !is_sel {
                        changed = Some(i);
                    }
                }
            });
        });
    changed
}

/// Crisp animated pill toggle switch (returns `true` when toggled).
pub fn toggle_switch(
    ui: &mut Ui,
    id_salt: &str,
    on: &mut bool,
    accent: Color32,
    p: Palette,
) -> bool {
    let desired = Vec2::new(40.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let clicked = resp.clicked();
    if clicked {
        *on = !*on;
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(egui::Id::unique(("tog_sw", id_salt)), *on, 0.14);
    let painter = ui.painter();
    let track_fill = lerp_color(p.recessed, accent, t);
    let track_border = lerp_color(p.border, accent, t);
    painter.rect_filled(rect, CornerRadius::same(11), track_fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(11),
        Stroke::new(1.0, track_border),
        StrokeKind::Inside,
    );
    let knob_x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);
    painter.circle_filled(Pos2::new(knob_x, rect.center().y), 7.5, Color32::WHITE);
    clicked
}

/// Compact live status badge with pulsing core indicator.
pub fn status_pill(ui: &mut Ui, label: &str, color: Color32, pulsing: bool, time: f64) {
    let pulse = if pulsing {
        ((time * 4.2).sin() * 0.5 + 0.5) as f32
    } else {
        0.35
    };
    let g = ui
        .painter()
        .layout_no_wrap(label.to_owned(), sora(11.5), color);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(g.size().x + 28.0, 26.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(13), with_alpha(color, 26));
    painter.rect_stroke(
        rect,
        CornerRadius::same(13),
        Stroke::new(1.0, with_alpha(color, 100)),
        StrokeKind::Inside,
    );
    let dot = Pos2::new(rect.left() + 12.0, rect.center().y);
    if pulsing {
        painter.circle_filled(
            dot,
            3.8 + pulse * 3.0,
            with_alpha(color, (40.0 + pulse * 60.0) as u8),
        );
    }
    painter.circle_filled(dot, 3.5, color);
    painter.text(
        Pos2::new(rect.left() + 21.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        sora(11.5),
        color,
    );
}

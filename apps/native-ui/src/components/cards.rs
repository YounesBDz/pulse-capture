//! Clean surface cards, section headers, stat tiles, setting rows, and empty states.

use egui::{Color32, CornerRadius, Frame, Margin, Pos2, RichText, Shadow, Stroke, Ui};

use crate::icons::{Icon, paint_icon};
use crate::theme::{Palette, sora, spacing, with_alpha};

/// Standard charcoal surface card with controlled shadow and minimal 1px border.
pub fn panel_card(p: Palette) -> Frame {
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(spacing::RADIUS_LG))
        .inner_margin(Margin::same(spacing::MD as i8))
        .shadow(Shadow {
            offset: [0, 4],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(if p.is_dark { 64 } else { 14 }),
        })
}

/// Elevated secondary card for nested panels and callouts.
pub fn elevated_card(p: Palette) -> Frame {
    Frame::new()
        .fill(p.elevated)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(spacing::RADIUS_MD))
        .inner_margin(Margin::same(12))
}

/// Clean section header with optional right-aligned subtitle.
pub fn section_header(ui: &mut Ui, title: &str, subtitle: &str, p: Palette) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(sora(15.5)).color(p.text));
        if !subtitle.is_empty() {
            ui.add_space(spacing::SM);
            ui.label(RichText::new(subtitle).size(12.0).color(p.muted));
        }
    });
}

/// Compact KPI / telemetry tile with thin accent bar and clean value hierarchy.
pub fn stat_tile(ui: &mut Ui, label: &str, value: &str, detail: &str, accent: Color32, p: Palette) {
    let resp = panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(78.0);
        ui.label(RichText::new(label).size(11.5).strong().color(p.muted));
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(value).font(sora(18.5)).color(p.text)).truncate());
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(detail).size(11.5).color(accent)).truncate());
    });
    let r = resp.response.rect;
    ui.painter().line_segment(
        [
            Pos2::new(r.left() + 14.0, r.top() + 1.0),
            Pos2::new(r.right() - 14.0, r.top() + 1.0),
        ],
        Stroke::new(1.5, with_alpha(accent, 130)),
    );
}

/// Consistent Settings row: title + helper description on the left, interactive widget on the right.
pub fn setting_row(
    ui: &mut Ui,
    title: &str,
    description: &str,
    p: Palette,
    control: impl FnOnce(&mut Ui),
) {
    egui::Sides::new().show(
        ui,
        |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(title).size(13.5).strong().color(p.text));
                if !description.is_empty() {
                    ui.label(RichText::new(description).size(11.5).color(p.muted));
                }
            });
        },
        |ui| {
            control(ui);
        },
    );
}

/// Clean empty-state box with vector icon, title, and helper copy.
pub fn empty_state(ui: &mut Ui, icon: Icon, title: &str, body: &str, p: Palette) {
    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical_centered(|ui| {
            ui.add_space(spacing::LG);
            paint_icon(ui, icon, 28.0, p.muted);
            ui.add_space(spacing::SM);
            ui.label(RichText::new(title).font(sora(15.0)).color(p.text));
            ui.add_space(4.0);
            ui.label(RichText::new(body).size(12.5).color(p.muted));
            ui.add_space(spacing::LG);
        });
    });
}

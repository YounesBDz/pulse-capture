//! Toast notifications and reusable modal confirmation helpers.

use std::time::Instant;

use egui::{Color32, CornerRadius, Frame, Margin, RichText, Shadow, Stroke, Vec2};

use crate::theme::{Palette, sora, spacing, with_alpha};

pub struct Toast {
    pub title: String,
    pub detail: String,
    pub color: Color32,
    pub created: Instant,
    pub expires: Instant,
}

/// Renders the active toast notification in the bottom-right corner with progress decay bar.
pub fn render_toast(ctx: &egui::Context, toast_slot: &mut Option<Toast>, p: Palette) {
    let Some(ref toast) = *toast_slot else {
        return;
    };
    let now = Instant::now();
    if now >= toast.expires {
        *toast_slot = None;
        return;
    }

    let total = (toast.expires - toast.created).as_secs_f32().max(0.1);
    let rem = (toast.expires - now).as_secs_f32().clamp(0.0, total);
    let frac = rem / total;
    let enter = ((now - toast.created).as_secs_f32() / 0.16).clamp(0.0, 1.0);
    let slide_y = -20.0 + (1.0 - enter) * 12.0;

    egui::Area::new(egui::Id::unique("pulse_toast_v2"))
        .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-20.0, slide_y))
        .order(egui::Order::Tooltip)
        .show(ctx, |ui| {
            Frame::new()
                .fill(p.surface)
                .stroke(Stroke::new(1.2, with_alpha(toast.color, 170)))
                .corner_radius(CornerRadius::same(spacing::RADIUS_MD))
                .inner_margin(Margin::symmetric(14, 10))
                .shadow(Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 0,
                    color: Color32::from_black_alpha(110),
                })
                .show(ui, |ui| {
                    ui.set_min_width(220.0);
                    ui.label(
                        RichText::new(&toast.title)
                            .font(sora(13.0))
                            .color(toast.color),
                    );
                    if !toast.detail.is_empty() {
                        ui.add_space(2.0);
                        ui.label(RichText::new(&toast.detail).size(12.0).color(p.text));
                    }
                    ui.add_space(6.0);
                    let (bar, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width().max(180.0), 3.0),
                        egui::Sense::hover(),
                    );
                    ui.painter()
                        .rect_filled(bar, CornerRadius::same(2), p.recessed);
                    let fill = egui::Rect::from_min_size(
                        bar.min,
                        Vec2::new(bar.width() * frac, bar.height()),
                    );
                    ui.painter()
                        .rect_filled(fill, CornerRadius::same(2), toast.color);
                });
        });
}

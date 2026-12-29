//! Live audio waveform, horizontal channel dB meters, and resource utilization bars.

use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::theme::gradients::{
    GRAD_BRAND_VIOLET, GRAD_CYBER_CYAN, GRAD_RECORDING_RED, GRAD_SUCCESS_GREEN, GradientSpec,
    paint_rounded_gradient,
};
use crate::theme::{Palette, RecordVisualState, lerp_color, spacing, with_alpha};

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
    let avail_w = ui.available_width().max(160.0);
    let height = 52.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, height), Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, CornerRadius::same(spacing::RADIUS_MD), p.recessed);
    painter.rect_stroke(
        rect,
        CornerRadius::same(spacing::RADIUS_MD),
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );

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
    let bar_w = (step * 0.54).clamp(2.5, 7.5);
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
                        0.08 + 0.04 * phase
                    }
                }
                RecordVisualState::Paused => 0.09 + 0.03 * phase,
                RecordVisualState::Idle if replay_active => {
                    if lvl > 0.015 {
                        (lvl * 0.85).clamp(0.07, 1.0)
                    } else {
                        0.07 + 0.03 * phase
                    }
                }
                RecordVisualState::Idle => 0.05 + 0.02 * phase,
            }
        };

        let half_h = if !meter_available {
            1.5
        } else {
            (amp * max_half_h).max(2.0)
        };
        let col = if !meter_available {
            with_alpha(p.muted, 65)
        } else {
            match state {
                RecordVisualState::Recording => {
                    if amp > 0.72 {
                        p.recording
                    } else if amp > 0.42 {
                        lerp_color(p.primary, p.recording, (amp - 0.42) / 0.30)
                    } else {
                        lerp_color(p.accent, p.primary, amp / 0.42)
                    }
                }
                RecordVisualState::Paused => with_alpha(p.warning, 175),
                RecordVisualState::Idle if replay_active => with_alpha(p.accent, 195),
                RecordVisualState::Idle => with_alpha(p.muted, 95),
            }
        };

        let bar_rect = Rect::from_center_size(Pos2::new(x, mid_y), Vec2::new(bar_w, half_h * 2.0));
        painter.rect_filled(bar_rect, CornerRadius::same(2), col);
    }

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
        Pos2::new(rect.right() - 10.0, rect.top() + 8.0),
        egui::Align2::RIGHT_TOP,
        tag,
        egui::FontId::proportional(9.5),
        with_alpha(p.muted, 180),
    );
}

/// Clean horizontal level / progress bar with semantic accent color.
pub fn paint_progress_bar(ui: &mut Ui, frac: f32, accent: Color32, height: f32, p: Palette) {
    let w = ui.available_width().max(80.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same((height * 0.5) as u8), p.recessed);
    let clamped = frac.clamp(0.0, 1.0);
    if clamped > 0.005 {
        let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * clamped, rect.height()));
        let grad = if accent == p.accent {
            GRAD_CYBER_CYAN
        } else if accent == p.success {
            GRAD_SUCCESS_GREEN
        } else if accent == p.recording || accent == p.error {
            GRAD_RECORDING_RED
        } else if accent == p.primary {
            GRAD_BRAND_VIOLET
        } else {
            GradientSpec::two(90.0, lerp_color(accent, Color32::BLACK, 0.12), accent)
        };
        paint_rounded_gradient(painter, fill, (height * 0.5).min(4.0), grad);
    }
}

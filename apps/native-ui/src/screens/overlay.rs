//! Screen G: OVERLAY — Floating Multi-Viewport HUD Configuration & Live Visual Preview.

use egui::{CornerRadius, Frame, Margin, RichText, Stroke, Ui, Vec2};

use crate::app::{PulseNativeApp, format_duration};
use crate::components::buttons::{primary_button, segmented_tabs, status_pill, toggle_switch};
use crate::components::cards::{panel_card, section_header, setting_row};
use crate::fps_etw::EtwFpsState;
use crate::icons::Icon;
use crate::theme::{Palette, sora, spacing};

pub fn render(app: &mut PulseNativeApp, ui: &mut Ui, p: Palette) {
    let time = ui.input(|i| i.time);
    let mut changed = false;

    // 1. Live Overlay Preview Card
    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::Sides::new().show(
            ui,
            |ui| {
                section_header(
                    ui,
                    "Floating Game Overlay",
                    "Always-on-top HUD window with no DLL injection",
                    p,
                );
            },
            |ui| {
                if primary_button(
                    ui,
                    "ov_toggle_live",
                    Some(Icon::Overlay),
                    if app.overlay_pinned {
                        "Hide Overlay"
                    } else {
                        "Show Overlay"
                    },
                    if app.overlay_pinned {
                        p.recording
                    } else {
                        p.primary
                    },
                    34.0,
                    p,
                    &format!("Toggle overlay ({})", app.settings.hotkeys.toggle_overlay),
                )
                .clicked()
                {
                    app.overlay_pinned = !app.overlay_pinned;
                    app.overlay_flash_until = None;
                    if app.overlay_pinned {
                        app.overlay_needs_reposition = true;
                    }
                }
            },
        );

        ui.add_space(spacing::MD);

        // Simulated Live Preview Pill matching the actual multi-viewport HUD
        Frame::new()
            .fill(p.recessed)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(CornerRadius::same(spacing::RADIUS_MD))
            .inner_margin(Margin::symmetric(16, 20))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    Frame::new()
                        .fill(p.sidebar)
                        .stroke(Stroke::new(1.2, p.primary))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                let status_lbl = if app.telemetry.recording {
                                    format_duration(app.telemetry.elapsed_sec)
                                } else if app.telemetry.replay_active {
                                    "REPLAY".into()
                                } else {
                                    "READY".into()
                                };
                                status_pill(
                                    ui,
                                    &status_lbl,
                                    if app.telemetry.recording {
                                        p.recording
                                    } else {
                                        p.success
                                    },
                                    app.telemetry.recording,
                                    time,
                                );
                                if !app.overlay_compact {
                                    if app.settings.overlay_show_fps {
                                        ui.label(
                                            RichText::new(format!(
                                                "{:.0} FPS",
                                                app.telemetry.live_fps.max(app.settings.fps as f32)
                                            ))
                                            .font(sora(12.0))
                                            .color(p.accent),
                                        );
                                    }
                                    if app.settings.overlay_show_telemetry {
                                        ui.label(
                                            RichText::new(format!(
                                                "CPU {:.0}% · RAM {:.1}G",
                                                app.telemetry.cpu_percent,
                                                app.telemetry.ram_used_gb
                                            ))
                                            .size(11.5)
                                            .color(p.muted),
                                        );
                                    }
                                    ui.label(
                                        RichText::new("● Rec  |  Replay  |  Shot")
                                            .size(11.5)
                                            .color(p.text),
                                    );
                                }
                            });
                        });
                });
            });
    });

    ui.add_space(spacing::MD);

    // 2. Layout, Position & Telemetry Controls
    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_header(ui, "Layout & Position", "", p);
        ui.add_space(spacing::SM);

        setting_row(
            ui,
            "Screen Corner",
            "Anchor position for the floating HUD (you can also drag the overlay anywhere).",
            p,
            |ui| {
                let corners = ["top-right", "top-left", "bottom-right", "bottom-left"];
                let sel = corners
                    .iter()
                    .position(|&c| c == app.settings.overlay_position)
                    .unwrap_or(0);
                if let Some(ni) = segmented_tabs(
                    ui,
                    "ov_corner_tabs",
                    &["Top Right", "Top Left", "Bottom Right", "Bottom Left"],
                    sel,
                    p.primary,
                    p,
                ) {
                    app.settings.overlay_position = corners[ni].into();
                    app.overlay_needs_reposition = true;
                    changed = true;
                }
            },
        );

        ui.add_space(spacing::SM);
        ui.separator();
        ui.add_space(spacing::SM);

        setting_row(
            ui,
            "Overlay Size Mode",
            "Switch between compact status pill and expanded HUD with quick controls.",
            p,
            |ui| {
                let sel = if app.overlay_compact { 0 } else { 1 };
                if let Some(ni) = segmented_tabs(
                    ui,
                    "ov_size_mode",
                    &["Compact", "Expanded"],
                    sel,
                    p.accent,
                    p,
                ) {
                    app.overlay_compact = ni == 0;
                    app.overlay_needs_reposition = true;
                }
            },
        );

        ui.add_space(spacing::SM);
        ui.separator();
        ui.add_space(spacing::SM);

        setting_row(
            ui,
            "Show Live FPS Counter",
            "Displays live capture FPS or zero-DLL-injection ETW game FPS inside the overlay.",
            p,
            |ui| {
                changed |= toggle_switch(
                    ui,
                    "ov_show_fps",
                    &mut app.settings.overlay_show_fps,
                    p.accent,
                    p,
                );
            },
        );

        if app.settings.overlay_show_fps {
            ui.add_space(spacing::SM);
            ui.horizontal(|ui| {
                ui.add_space(Vec2::new(12.0, 0.0).x);
                let modes = ["capture", "game_etw"];
                let sel = modes
                    .iter()
                    .position(|&m| m == app.settings.overlay_fps_mode)
                    .unwrap_or(0);
                if let Some(ni) = segmented_tabs(
                    ui,
                    "ov_fps_mode",
                    &["Capture FPS (No Admin)", "Game FPS (ETW)"],
                    sel,
                    p.primary,
                    p,
                ) {
                    app.settings.overlay_fps_mode = modes[ni].into();
                    app.sync_etw_monitor();
                    changed = true;
                }
            });
            let note = match app.etw_fps.state() {
                EtwFpsState::Active => ("ETW DXGI present monitor active.", p.success),
                EtwFpsState::NeedsPermission => (
                    "ETW Game FPS needs Administrator or Performance Log Users. Using Capture FPS.",
                    p.warning,
                ),
                EtwFpsState::Unavailable(_) => (
                    "ETW unavailable on this system. Using Capture FPS.",
                    p.warning,
                ),
                EtwFpsState::Inactive => ("Capture FPS works without admin privileges.", p.muted),
            };
            ui.label(RichText::new(note.0).size(11.5).color(note.1));
        }

        ui.add_space(spacing::SM);
        ui.separator();
        ui.add_space(spacing::SM);

        setting_row(
            ui,
            "Show Performance Telemetry",
            "Optionally displays live CPU % and RAM usage inside the expanded floating overlay.",
            p,
            |ui| {
                changed |= toggle_switch(
                    ui,
                    "ov_show_telem",
                    &mut app.settings.overlay_show_telemetry,
                    p.primary,
                    p,
                );
                if changed {
                    app.overlay_needs_reposition = true;
                }
            },
        );
    });

    if changed {
        app.save_settings();
    }
}

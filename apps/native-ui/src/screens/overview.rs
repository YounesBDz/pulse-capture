//! Screen A: OVERVIEW — Competitive Gaming Command Center.

use egui::{Color32, CornerRadius, CursorIcon, RichText, Stroke, Ui, Vec2};
use pulse_capture_core::gallery::ClipItem;

use crate::app::navigation::NavRoute;
use crate::app::{PulseNativeApp, format_bytes, format_duration};
use crate::components::buttons::{
    circular_record_button, primary_button, secondary_button, status_pill,
};
use crate::components::cards::{elevated_card, empty_state, panel_card, section_header, stat_tile};
use crate::components::telemetry::{paint_audio_waveform, paint_progress_bar};
use crate::icons::Icon;
use crate::theme::gradients::{GRAD_GAMING_AURORA, build_rounded_gradient_shape};
use crate::theme::{Palette, RecordVisualState, sora, spacing, typography, with_alpha};

pub fn render(app: &mut PulseNativeApp, ui: &mut Ui, p: Palette) {
    let time = ui.input(|i| i.time);
    let rec_state = app.record_visual_state();

    // 1. Welcome Header + Detected Game Pill
    egui::Sides::new().show(
        ui,
        |ui| {
            ui.vertical(|ui| {
                ui.label(typography::h1("Pulse Capture", p.text));
                ui.add_space(2.0);
                ui.label(
                    RichText::new(format!(
                        "{} · {} FPS · {} Mbps · {}",
                        app.settings.resolution,
                        app.settings.fps,
                        app.settings.bitrate_mbps,
                        if app.settings.video_codec == "hevc" {
                            "HEVC"
                        } else {
                            "H.264"
                        }
                    ))
                    .size(12.5)
                    .color(p.muted),
                );
            });
        },
        |ui| {
            ui.horizontal_centered(|ui| {
                if let Some(ref game) = app.detected_game {
                    status_pill(ui, &format!("GAME: {}", game.title), p.success, false, time);
                } else {
                    status_pill(
                        ui,
                        if app.settings.desktop_capture_enabled {
                            "DESKTOP READY"
                        } else {
                            "GAME-ONLY PRIVACY"
                        },
                        p.accent,
                        false,
                        time,
                    );
                }
                ui.add_space(spacing::SM);
                if secondary_button(
                    ui,
                    "ov_open_studio",
                    Some(Icon::Capture),
                    "Capture Studio",
                    p.primary,
                    false,
                    32.0,
                    p,
                    "Open full Capture Studio controls",
                )
                .clicked()
                {
                    app.nav = NavRoute::CaptureStudio;
                }
            });
        },
    );

    ui.add_space(spacing::MD);

    // 2. Primary Recording Deck (Gaming Aurora hero gradient in dark mode, clean card in light mode)
    let hero_bg_idx = ui.painter().add(egui::Shape::Noop);
    let hero_resp = egui::Frame::new()
        .fill(if p.is_dark {
            Color32::TRANSPARENT
        } else {
            p.surface
        })
        .stroke(Stroke::new(
            1.0,
            if p.is_dark {
                with_alpha(p.primary, 95)
            } else {
                p.border
            },
        ))
        .corner_radius(CornerRadius::same(spacing::RADIUS_PANEL))
        .inner_margin(egui::Margin::same(spacing::MD as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let rec_tip = if app.telemetry.recording {
                    format!("Stop Recording ({})", app.settings.hotkeys.toggle_record)
                } else {
                    format!("Start Recording ({})", app.settings.hotkeys.toggle_record)
                };
                if circular_record_button(ui, rec_state, time, p, &rec_tip).clicked() {
                    app.toggle_record(p);
                }

                ui.add_space(spacing::MD);

                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        let (badge_txt, badge_col, pulsing) = match rec_state {
                            RecordVisualState::Recording => (
                                format!(
                                    "RECORDING  {}",
                                    format_duration(app.telemetry.elapsed_sec)
                                ),
                                p.recording,
                                true,
                            ),
                            RecordVisualState::Paused => (
                                format!("PAUSED  {}", format_duration(app.telemetry.elapsed_sec)),
                                p.warning,
                                false,
                            ),
                            RecordVisualState::Idle if app.telemetry.replay_active => (
                                format!(
                                    "INSTANT REPLAY  {}s / {}s",
                                    app.telemetry.replay_buffered_sec as u32,
                                    app.settings.replay_seconds
                                ),
                                p.accent,
                                false,
                            ),
                            RecordVisualState::Idle => ("STANDBY".into(), p.success, false),
                        };
                        status_pill(ui, &badge_txt, badge_col, pulsing, time);

                        if let Some(ref game) = app.detected_game {
                            ui.add_space(spacing::SM);
                            ui.label(
                                RichText::new(format!(
                                    "Detected: {} ({})",
                                    game.title, game.exe_name
                                ))
                                .size(12.0)
                                .color(p.muted),
                            );
                        }
                    });

                    ui.add_space(spacing::SM);

                    // Immediate Quick Actions Row
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(spacing::SM);

                        if app.telemetry.recording {
                            let paused = app.telemetry.paused;
                            if secondary_button(
                                ui,
                                "ov_pause",
                                Some(if paused { Icon::Play } else { Icon::Pause }),
                                if paused { "Resume" } else { "Pause" },
                                p.warning,
                                paused,
                                36.0,
                                p,
                                "Pause or resume current recording",
                            )
                            .clicked()
                            {
                                app.toggle_pause_now(p);
                            }
                        }

                        let rep_on = app.telemetry.replay_active;
                        if secondary_button(
                            ui,
                            "ov_replay_toggle",
                            Some(Icon::Replay),
                            if rep_on {
                                "Replay Armed"
                            } else {
                                "Arm Instant Replay"
                            },
                            p.accent,
                            rep_on,
                            36.0,
                            p,
                            "Toggle rolling in-memory GOP Instant Replay buffer",
                        )
                        .clicked()
                        {
                            app.toggle_replay_arm(p);
                        }

                        if rep_on
                            && primary_button(
                                ui,
                                "ov_save_replay",
                                Some(Icon::Folder),
                                "Save Replay",
                                p.success,
                                36.0,
                                p,
                                &format!(
                                    "Save buffered clip ({})",
                                    app.settings.hotkeys.save_replay
                                ),
                            )
                            .clicked()
                        {
                            app.save_replay_now(p);
                        }

                        if secondary_button(
                            ui,
                            "ov_ss",
                            Some(Icon::Camera),
                            "Screenshot",
                            p.accent,
                            false,
                            36.0,
                            p,
                            &format!(
                                "Capture PNG screenshot ({})",
                                app.settings.hotkeys.screenshot
                            ),
                        )
                        .clicked()
                        {
                            app.take_screenshot_now(p);
                        }

                        if (app.telemetry.recording || rep_on)
                            && secondary_button(
                                ui,
                                "ov_bm",
                                Some(Icon::Bookmark),
                                "Bookmark",
                                p.warning,
                                false,
                                36.0,
                                p,
                                &format!(
                                    "Drop highlight marker ({})",
                                    app.settings.hotkeys.bookmark
                                ),
                            )
                            .clicked()
                        {
                            app.add_bookmark_now(p);
                        }
                    });
                });
            });

            ui.add_space(spacing::MD);
            paint_audio_waveform(
                ui,
                &app.audio_wave_bars,
                rec_state,
                app.telemetry.replay_active,
                app.engine.audio_meter_available(),
                time,
                p,
            );
        });
    if p.is_dark {
        ui.painter().set(
            hero_bg_idx,
            build_rounded_gradient_shape(
                hero_resp.response.rect,
                spacing::RADIUS_PANEL as f32,
                GRAD_GAMING_AURORA.adjusted(-0.14),
            ),
        );
    }

    ui.add_space(spacing::MD);

    // 3. System & Capture Performance Telemetry (Responsive 4-up / 2-up)
    let wide = ui.available_width() >= 760.0;
    let cols = if wide { 4 } else { 2 };
    let metrics = [
        (
            "Capture Performance",
            if app.telemetry.recording || app.telemetry.replay_active {
                format!("{:.1} FPS", app.telemetry.live_fps)
            } else {
                format!("{} FPS target", app.settings.fps)
            },
            if app.gpu.nvenc_available {
                "NVENC Zero-Copy".to_string()
            } else {
                "HW / SW Auto".to_string()
            },
            p.success,
        ),
        (
            "GPU Engine",
            if app.gpu.nvenc_available {
                "NVENC".into()
            } else {
                "Active".into()
            },
            app.gpu.name.clone(),
            p.primary,
        ),
        (
            "CPU & Memory",
            format!("{:.1}% CPU", app.telemetry.cpu_percent),
            format!(
                "{:.1} / {:.1} GB RAM",
                app.telemetry.ram_used_gb, app.telemetry.ram_total_gb
            ),
            p.accent,
        ),
        (
            "Storage Free",
            format!("{:.1} GB", app.telemetry.disk_free_gb),
            format!("of {:.0} GB total", app.telemetry.disk_total_gb),
            p.warning,
        ),
    ];

    for chunk in metrics.chunks(cols) {
        ui.columns(chunk.len(), |c| {
            for (i, (lbl, val, sub, col)) in chunk.iter().enumerate() {
                stat_tile(&mut c[i], lbl, val, sub, *col, p);
            }
        });
        if !wide {
            ui.add_space(spacing::SM);
        }
    }

    ui.add_space(spacing::MD);

    // Storage capacity bar if storage auto-cap is enabled
    if app.settings.max_storage_gb > 0 {
        elevated_card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let total_bytes: u64 = app.clips.iter().map(|c| c.size_bytes).sum();
            let cap_bytes = app.settings.max_storage_gb as u64 * 1024 * 1024 * 1024;
            let frac = (total_bytes as f64 / cap_bytes.max(1) as f64) as f32;
            egui::Sides::new().show(
                ui,
                |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Library Storage: {} / {} GB cap",
                            format_bytes(total_bytes),
                            app.settings.max_storage_gb
                        ))
                        .size(12.0)
                        .strong()
                        .color(p.text),
                    );
                },
                |ui| {
                    ui.label(
                        RichText::new("Starred favorites protected")
                            .size(11.5)
                            .color(p.muted),
                    );
                },
            );
            ui.add_space(6.0);
            paint_progress_bar(
                ui,
                frac,
                if frac > 0.85 { p.warning } else { p.primary },
                6.0,
                p,
            );
        });
        ui.add_space(spacing::MD);
    }

    // 4. Recent Highlights Strip
    egui::Sides::new().show(
        ui,
        |ui| {
            section_header(
                ui,
                "Recent Highlights",
                "Click any clip to open in Clip Editor",
                p,
            )
        },
        |ui| {
            ui.horizontal(|ui| {
                if secondary_button(
                    ui,
                    "ov_open_dir",
                    Some(Icon::Folder),
                    "Open Folder",
                    p.warning,
                    false,
                    30.0,
                    p,
                    "Open recordings folder",
                )
                .clicked()
                {
                    let res = app.settings.ensure_output_dir();
                    app.open_folder_or_toast(res, p);
                }
                if secondary_button(
                    ui,
                    "ov_all_clips",
                    Some(Icon::Gallery),
                    "View Library",
                    p.primary,
                    false,
                    30.0,
                    p,
                    "Browse all recordings and screenshots",
                )
                .clicked()
                {
                    app.refresh_clips();
                    app.nav = NavRoute::Library;
                }
            });
        },
    );
    ui.add_space(spacing::SM);

    if app.clips.is_empty() {
        empty_state(
            ui,
            Icon::Gallery,
            "No highlights captured yet",
            &format!(
                "Press {} or click Record above to capture your first clip.",
                app.settings.hotkeys.toggle_record
            ),
            p,
        );
    } else {
        let grid_cols = if ui.available_width() >= 960.0 {
            3
        } else if ui.available_width() >= 600.0 {
            2
        } else {
            1
        };
        let recent: Vec<ClipItem> = app.clips.iter().take(6).cloned().collect();
        for c in &recent {
            app.request_thumbnail(c);
        }
        let mut open_clip: Option<ClipItem> = None;
        for row in recent.chunks(grid_cols) {
            ui.columns(grid_cols, |cols_ui| {
                for (i, clip) in row.iter().enumerate() {
                    panel_card(p).show(&mut cols_ui[i], |ui| {
                        ui.set_width(ui.available_width());
                        let thumb_h = 124.0;
                        if let Some(tex) = app.thumbs.get(&clip.path) {
                            let resp = ui.add(
                                egui::Image::new(tex)
                                    .fit_to_exact_size(Vec2::new(ui.available_width(), thumb_h))
                                    .corner_radius(8.0)
                                    .sense(egui::Sense::click()),
                            );
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                ui.painter().rect_stroke(
                                    resp.rect,
                                    CornerRadius::same(8),
                                    Stroke::new(1.5, p.primary),
                                    egui::StrokeKind::Inside,
                                );
                                ui.painter().circle_filled(
                                    resp.rect.center(),
                                    18.0,
                                    with_alpha(p.primary, 220),
                                );
                                ui.painter().text(
                                    resp.rect.center() + Vec2::new(1.5, 0.0),
                                    egui::Align2::CENTER_CENTER,
                                    "▶",
                                    egui::FontId::proportional(14.0),
                                    Color32::WHITE,
                                );
                            }
                            if resp.clicked() {
                                open_clip = Some(clip.clone());
                            }
                        } else {
                            let btn = egui::Button::new(
                                RichText::new(if clip.kind == "video" {
                                    "VIDEO"
                                } else {
                                    "IMAGE"
                                })
                                .font(sora(12.0))
                                .color(p.muted),
                            )
                            .min_size(Vec2::new(ui.available_width(), thumb_h))
                            .fill(p.recessed)
                            .corner_radius(CornerRadius::same(8));
                            if ui.add(btn).clicked() {
                                open_clip = Some(clip.clone());
                            }
                        }
                        ui.add_space(6.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(&clip.name).size(13.0).strong().color(p.text),
                            )
                            .truncate(),
                        );
                        let meta = format!(
                            "{}{}{}",
                            clip.game_folder
                                .as_deref()
                                .map(|g| format!("{g} · "))
                                .unwrap_or_default(),
                            format_bytes(clip.size_bytes),
                            clip.duration_sec
                                .map(|d| format!(" · {}", format_duration(d)))
                                .unwrap_or_default()
                        );
                        ui.label(RichText::new(meta).size(11.5).color(p.muted));
                    });
                }
            });
            ui.add_space(spacing::SM);
        }
        if let Some(c) = open_clip {
            app.open_in_clip_editor(c);
        }
    }
}

//! Screen B: CAPTURE STUDIO — Central Recording, Source, Encoder, and Live Telemetry Workspace.

use egui::{Color32, CornerRadius, Frame, Margin, RichText, Stroke, Ui, Vec2};

use crate::app::{PulseNativeApp, format_duration};
use crate::components::buttons::{
    circular_record_button, primary_button, secondary_button, segmented_tabs, status_pill,
    toggle_switch,
};
use crate::components::cards::{elevated_card, panel_card, section_header};
use crate::components::telemetry::paint_audio_waveform;
use crate::icons::Icon;
use crate::theme::{Palette, RecordVisualState, lerp_color, sora, spacing, with_alpha};

pub fn render(app: &mut PulseNativeApp, ui: &mut Ui, p: Palette) {
    let time = ui.input(|i| i.time);
    let rec_state = app.record_visual_state();

    // Top Studio Canvas: Large Preview / Live Status Deck + Transport Controls
    let state_border = match rec_state {
        RecordVisualState::Recording => p.recording,
        RecordVisualState::Paused => p.warning,
        RecordVisualState::Idle if app.telemetry.replay_active => p.accent,
        RecordVisualState::Idle => p.border,
    };
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.2, lerp_color(p.border, state_border, 0.75)))
        .corner_radius(CornerRadius::same(spacing::RADIUS_LG))
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Gameplay Preview Stage: Opt-in real live monitor preview (~12 FPS GDI) or zero-overhead status deck
            let ctx = ui.ctx().clone();
            let mon_rect = app
                .sources
                .monitors
                .get(app.settings.monitor_index)
                .or_else(|| app.sources.monitors.first())
                .map(|m| (0, 0, m.width as i32, m.height as i32))
                .unwrap_or((0, 0, 0, 0));

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("CAPTURE STAGE")
                        .size(10.5)
                        .strong()
                        .color(p.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut live_on = app.live_preview.is_enabled();
                    if toggle_switch(ui, "cs_live_preview_tgl", &mut live_on, p.accent, p) {
                        app.live_preview.set_enabled(live_on);
                    }
                    ui.label(
                        RichText::new(if live_on {
                            "Live Preview ON"
                        } else {
                            "Live Preview OFF (0% overhead)"
                        })
                        .size(11.5)
                        .color(if live_on { p.accent } else { p.muted }),
                    );
                });
            });
            ui.add_space(6.0);

            let live_tex = app
                .live_preview
                .sync_and_update(&ctx, true, mon_rect)
                .cloned();
            let preview_h = (ui.available_width() * 0.28).clamp(170.0, 280.0);
            Frame::new()
                .fill(p.recessed)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(spacing::RADIUS_MD))
                .show(ui, |ui| {
                    ui.set_min_size(Vec2::new(ui.available_width(), preview_h));
                    ui.set_max_size(Vec2::new(ui.available_width(), preview_h));

                    if let Some(tex) = live_tex {
                        let img_rect = ui.max_rect();
                        ui.put(
                            img_rect,
                            egui::Image::new(&tex)
                                .fit_to_exact_size(img_rect.size())
                                .corner_radius(spacing::RADIUS_MD as f32),
                        );
                        // Floating status pill over top-left of live preview
                        let pill_rect = egui::Rect::from_min_size(
                            img_rect.min + Vec2::new(12.0, 10.0),
                            Vec2::new(260.0, 28.0),
                        );
                        ui.scope_builder(egui::UiBuilder::new().max_rect(pill_rect), |ui| {
                            let (lbl, col, pulse) = match rec_state {
                                RecordVisualState::Recording => (
                                    format!(
                                        "LIVE REC  {}",
                                        format_duration(app.telemetry.elapsed_sec)
                                    ),
                                    p.recording,
                                    true,
                                ),
                                RecordVisualState::Paused => (
                                    format!(
                                        "PAUSED  {}",
                                        format_duration(app.telemetry.elapsed_sec)
                                    ),
                                    p.warning,
                                    false,
                                ),
                                RecordVisualState::Idle if app.telemetry.replay_active => (
                                    format!(
                                        "REPLAY  {}s / {}s",
                                        app.telemetry.replay_buffered_sec as u32,
                                        app.settings.replay_seconds
                                    ),
                                    p.accent,
                                    false,
                                ),
                                RecordVisualState::Idle => {
                                    ("LIVE PREVIEW".into(), p.success, false)
                                }
                            };
                            status_pill(ui, &lbl, col, pulse, time);
                        });
                    } else {
                        let latest_tex = app
                            .clips
                            .first()
                            .and_then(|c| app.thumbs.get(&c.path))
                            .cloned();

                        ui.vertical_centered(|ui| {
                            if let Some(tex) = latest_tex {
                                let img_rect = ui.max_rect();
                                ui.put(
                                    img_rect,
                                    egui::Image::new(&tex)
                                        .fit_to_exact_size(img_rect.size())
                                        .corner_radius(spacing::RADIUS_MD as f32)
                                        .tint(Color32::from_rgba_unmultiplied(255, 255, 255, 95)),
                                );
                            }
                            ui.add_space(preview_h * 0.24);
                            let (lbl, col, pulse) = match rec_state {
                                RecordVisualState::Recording => (
                                    format!(
                                        "LIVE CAPTURE  {}",
                                        format_duration(app.telemetry.elapsed_sec)
                                    ),
                                    p.recording,
                                    true,
                                ),
                                RecordVisualState::Paused => (
                                    format!(
                                        "PAUSED  {}",
                                        format_duration(app.telemetry.elapsed_sec)
                                    ),
                                    p.warning,
                                    false,
                                ),
                                RecordVisualState::Idle if app.telemetry.replay_active => (
                                    format!(
                                        "REPLAY BUFFER ACTIVE  {}s / {}s",
                                        app.telemetry.replay_buffered_sec as u32,
                                        app.settings.replay_seconds
                                    ),
                                    p.accent,
                                    false,
                                ),
                                RecordVisualState::Idle => {
                                    ("READY TO CAPTURE".into(), p.success, false)
                                }
                            };
                            status_pill(ui, &lbl, col, pulse, time);
                            ui.add_space(spacing::SM);
                            let target_desc = match app.settings.capture_mode.as_str() {
                                "window" => {
                                    app.settings.window_title.clone().unwrap_or_else(|| {
                                        "Window Capture (select target below)".into()
                                    })
                                }
                                "display" => format!("Display {}", app.settings.monitor_index + 1),
                                _ => "Primary Full Screen (WGC Zero-Copy)".into(),
                            };
                            ui.label(RichText::new(target_desc).font(sora(15.0)).color(p.text));
                            ui.label(
                                RichText::new(format!(
                                    "{} · {} FPS · {} Mbps · {}",
                                    app.settings.resolution,
                                    app.settings.fps,
                                    app.settings.bitrate_mbps,
                                    app.settings.encoder_preference.to_uppercase()
                                ))
                                .size(12.0)
                                .color(p.muted),
                            );
                        });
                    }
                });

            ui.add_space(spacing::MD);

            // Transport Bar: Record Circle + Stop/Pause + Instant Replay + Save Replay + Screenshot
            ui.horizontal(|ui| {
                let tip = if app.telemetry.recording {
                    format!("Stop Recording ({})", app.settings.hotkeys.toggle_record)
                } else {
                    format!("Start Recording ({})", app.settings.hotkeys.toggle_record)
                };
                if circular_record_button(ui, rec_state, time, p, &tip).clicked() {
                    app.toggle_record(p);
                }

                ui.add_space(spacing::MD);

                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(spacing::SM);
                        if app.telemetry.recording {
                            let paused = app.telemetry.paused;
                            if secondary_button(
                                ui,
                                "cs_pause",
                                Some(if paused { Icon::Play } else { Icon::Pause }),
                                if paused { "Resume" } else { "Pause" },
                                p.warning,
                                paused,
                                38.0,
                                p,
                                "Pause or resume active recording",
                            )
                            .clicked()
                            {
                                app.toggle_pause_now(p);
                            }
                        }

                        let rep_on = app.telemetry.replay_active;
                        if secondary_button(
                            ui,
                            "cs_replay",
                            Some(Icon::Replay),
                            if rep_on {
                                "Stop Replay Buffer"
                            } else {
                                "Start Instant Replay"
                            },
                            p.accent,
                            rep_on,
                            38.0,
                            p,
                            "Toggle rolling GOP Instant Replay buffer",
                        )
                        .clicked()
                        {
                            app.toggle_replay_arm(p);
                        }

                        if rep_on
                            && primary_button(
                                ui,
                                "cs_save_replay",
                                Some(Icon::Folder),
                                "Save Replay",
                                p.success,
                                38.0,
                                p,
                                &format!("Save replay ({})", app.settings.hotkeys.save_replay),
                            )
                            .clicked()
                        {
                            app.save_replay_now(p);
                        }

                        if secondary_button(
                            ui,
                            "cs_ss",
                            Some(Icon::Camera),
                            "Screenshot",
                            p.accent,
                            false,
                            38.0,
                            p,
                            &format!("Take screenshot ({})", app.settings.hotkeys.screenshot),
                        )
                        .clicked()
                        {
                            app.take_screenshot_now(p);
                        }

                        if (app.telemetry.recording || rep_on)
                            && secondary_button(
                                ui,
                                "cs_bm",
                                Some(Icon::Bookmark),
                                "Bookmark",
                                p.warning,
                                false,
                                38.0,
                                p,
                                &format!("Add bookmark ({})", app.settings.hotkeys.bookmark),
                            )
                            .clicked()
                        {
                            app.add_bookmark_now(p);
                        }
                    });

                    ui.add_space(spacing::SM);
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
            });
        });

    ui.add_space(spacing::MD);

    // Lower Studio Deck: 2-column responsive layout (Source & Replay | Video Encoder & Telemetry)
    let two_col = ui.available_width() >= 780.0;
    if two_col {
        ui.columns(2, |cols| {
            render_source_and_replay_card(app, &mut cols[0], p);
            render_encoder_and_telemetry_card(app, &mut cols[1], p);
        });
    } else {
        render_source_and_replay_card(app, ui, p);
        ui.add_space(spacing::MD);
        render_encoder_and_telemetry_card(app, ui, p);
    }
}

fn render_source_and_replay_card(app: &mut PulseNativeApp, ui: &mut Ui, p: Palette) {
    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::Sides::new().show(
            ui,
            |ui| section_header(ui, "Capture Source", "", p),
            |ui| {
                if secondary_button(
                    ui,
                    "cs_refresh_src",
                    Some(Icon::Refresh),
                    "Refresh",
                    p.accent,
                    false,
                    28.0,
                    p,
                    "Refresh displays and open windows",
                )
                .clicked()
                {
                    app.refresh_sources();
                }
            },
        );
        ui.add_space(spacing::SM);

        let modes = ["fullscreen", "display", "window"];
        let sel = modes
            .iter()
            .position(|&m| m == app.settings.capture_mode)
            .unwrap_or(0);
        if let Some(ni) = segmented_tabs(
            ui,
            "cs_src_mode",
            &["Full Screen", "Display", "Window"],
            sel,
            p.primary,
            p,
        ) {
            app.settings.capture_mode = modes[ni].into();
            if modes[ni] == "window" {
                app.refresh_sources();
            }
            app.save_settings();
            app.restart_replay_if_active(p);
        }

        ui.add_space(spacing::SM);
        if app.settings.capture_mode == "display" {
            let mut saved = false;
            egui::ComboBox::from_id_salt("cs_disp_combo")
                .width(ui.available_width())
                .selected_text(format!("Display {}", app.settings.monitor_index + 1))
                .show_ui(ui, |ui| {
                    for m in &app.sources.monitors {
                        let txt = format!(
                            "Display {}{} ({}×{})",
                            m.index + 1,
                            if m.is_primary { " (Primary)" } else { "" },
                            m.width,
                            m.height
                        );
                        if ui
                            .selectable_value(&mut app.settings.monitor_index, m.index, txt)
                            .clicked()
                        {
                            saved = true;
                        }
                    }
                });
            if saved {
                app.save_settings();
                app.restart_replay_if_active(p);
            }
        } else if app.settings.capture_mode == "window" {
            let sel_title = app
                .settings
                .window_title
                .clone()
                .unwrap_or_else(|| "Select an open game or window...".into());
            let mut saved = false;
            egui::ComboBox::from_id_salt("cs_win_combo")
                .width(ui.available_width())
                .selected_text(sel_title)
                .show_ui(ui, |ui| {
                    for w in &app.sources.windows {
                        let txt = format!("{} ({}×{})", w.title, w.width, w.height);
                        let active = app.settings.window_hwnd == Some(w.hwnd);
                        if ui.selectable_label(active, txt).clicked() {
                            app.settings.window_hwnd = Some(w.hwnd);
                            app.settings.window_title = Some(w.title.clone());
                            saved = true;
                        }
                    }
                });
            if saved {
                app.save_settings();
                app.restart_replay_if_active(p);
            }
        } else {
            ui.label(
                RichText::new("Capturing primary display at native resolution via WGC.")
                    .size(12.0)
                    .color(p.muted),
            );
        }

        ui.add_space(spacing::MD);
        ui.separator();
        ui.add_space(spacing::SM);

        // Game-Only Privacy Toggle
        ui.horizontal(|ui| {
            let mut game_only = !app.settings.desktop_capture_enabled;
            if toggle_switch(ui, "cs_game_only", &mut game_only, p.primary, p) {
                app.settings.desktop_capture_enabled = !game_only;
                app.save_settings();
                if game_only && app.engine.is_replay_active() {
                    app.engine.stop_replay();
                    app.active_game_replay_hwnd = None;
                }
            }
            ui.label(
                RichText::new("Game-Only Privacy Mode (never record desktop)")
                    .size(12.5)
                    .color(p.text),
            );
        });

        ui.add_space(spacing::MD);
        section_header(ui, "Instant Replay Buffer", "", p);
        ui.add_space(spacing::XS + 2.0);
        let sl = ui.add(
            egui::Slider::new(&mut app.settings.replay_seconds, 30..=1200)
                .step_by(30.0)
                .suffix("s")
                .text("Duration"),
        );
        if sl.changed() {
            app.save_settings();
        }
        if sl.drag_stopped() {
            app.restart_replay_if_active(p);
        }
    });
}

fn render_encoder_and_telemetry_card(app: &mut PulseNativeApp, ui: &mut Ui, p: Palette) {
    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_header(ui, "Video & Encoder", "", p);
        ui.add_space(spacing::SM);

        let mut changed = false;
        let mut restart_replay = false;

        ui.horizontal(|ui| {
            ui.label(RichText::new("Resolution").size(12.5).color(p.muted));
            ui.add_space(spacing::SM);
            let res_opts = ["Native", "1080p", "720p"];
            let r_sel = res_opts
                .iter()
                .position(|&r| r == app.settings.resolution)
                .unwrap_or(0);
            if let Some(ni) = segmented_tabs(ui, "cs_res", &res_opts, r_sel, p.primary, p) {
                app.settings.resolution = res_opts[ni].into();
                changed = true;
                restart_replay = true;
            }
        });

        ui.add_space(spacing::SM);

        ui.horizontal(|ui| {
            ui.label(RichText::new("Frame Rate").size(12.5).color(p.muted));
            ui.add_space(spacing::SM);
            let fps_vals = [30u32, 60, 120];
            let f_sel = fps_vals
                .iter()
                .position(|&f| f == app.settings.fps)
                .unwrap_or(1);
            if let Some(ni) = segmented_tabs(
                ui,
                "cs_fps",
                &["30 FPS", "60 FPS", "120 FPS"],
                f_sel,
                p.accent,
                p,
            ) {
                app.settings.fps = fps_vals[ni];
                changed = true;
                restart_replay = true;
            }
        });

        ui.add_space(spacing::SM);

        ui.horizontal(|ui| {
            ui.label(RichText::new("Codec").size(12.5).color(p.muted));
            ui.add_space(spacing::SM);
            let codecs = ["h264", "hevc"];
            let c_sel = codecs
                .iter()
                .position(|&c| c == app.settings.video_codec)
                .unwrap_or(0);
            if let Some(ni) = segmented_tabs(
                ui,
                "cs_codec",
                &["H.264 (AVC)", "H.265 (HEVC)"],
                c_sel,
                p.primary,
                p,
            ) {
                app.settings.video_codec = codecs[ni].into();
                changed = true;
                restart_replay = true;
            }
        });

        ui.add_space(spacing::SM);

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Encoder").size(12.5).color(p.muted));
            ui.add_space(spacing::SM);
            let prefs = ["auto", "nvenc", "hw_mf", "software"];
            let e_sel = prefs
                .iter()
                .position(|&e| e == app.settings.encoder_preference)
                .unwrap_or(0);
            if let Some(ni) = segmented_tabs(
                ui,
                "cs_enc_pref",
                &["Auto", "NVENC", "AMF/QSV", "Software"],
                e_sel,
                p.accent,
                p,
            ) {
                app.settings.encoder_preference = prefs[ni].into();
                changed = true;
                restart_replay = true;
            }
        });

        ui.add_space(spacing::SM);

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Preset").size(12.5).color(p.muted));
            ui.add_space(spacing::SM);
            let presets = ["performance", "balanced", "quality"];
            let p_sel = presets
                .iter()
                .position(|&pr| pr == app.settings.encoder_preset)
                .unwrap_or(1);
            if let Some(ni) = segmented_tabs(
                ui,
                "cs_enc_preset",
                &["Performance", "Balanced", "Quality"],
                p_sel,
                p.primary,
                p,
            ) {
                app.settings.encoder_preset = presets[ni].into();
                changed = true;
                restart_replay = true;
            }
        });

        ui.add_space(spacing::SM);

        // Live hardware encoder probe badges
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Detected HW:").size(11.0).color(p.muted));
            let badge = |ui: &mut Ui, name: &str, ok: bool| {
                let col = if ok { p.success } else { p.muted };
                ui.label(
                    RichText::new(if ok {
                        format!("{name} OK")
                    } else {
                        format!("{name} N/A")
                    })
                    .size(11.0)
                    .strong()
                    .color(col),
                );
            };
            badge(ui, "NVENC", app.gpu.nvenc_available);
            badge(ui, "MF H.264", app.encoder_probe.hw_h264_mft);
            badge(ui, "MF HEVC", app.encoder_probe.hw_hevc_mft);
            badge(ui, "MF AV1", app.encoder_probe.hw_av1_mft);
        });

        ui.add_space(spacing::SM);

        let br = ui.add(
            egui::Slider::new(&mut app.settings.bitrate_mbps, 4..=60)
                .step_by(2.0)
                .suffix(" Mbps")
                .text("Bitrate"),
        );
        if br.changed() {
            changed = true;
        }
        if br.drag_stopped() {
            restart_replay = true;
        }

        if changed {
            app.save_settings();
        }
        if restart_replay {
            app.restart_replay_if_active(p);
        }

        ui.add_space(spacing::MD);
        elevated_card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let unique = app
                .engine
                .counters
                .unique_frames
                .load(std::sync::atomic::Ordering::Relaxed);
            let dup = app
                .engine
                .counters
                .duplicated_frames
                .load(std::sync::atomic::Ordering::Relaxed);
            let dropped = app
                .engine
                .counters
                .dropped_frames
                .load(std::sync::atomic::Ordering::Relaxed);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("Live {:.1} FPS", app.telemetry.live_fps))
                        .size(12.0)
                        .strong()
                        .color(p.success),
                );
                ui.label(RichText::new("·").color(p.muted));
                ui.label(
                    RichText::new(format!("Unique {unique}  Dup {dup}  Drop {dropped}"))
                        .size(11.5)
                        .color(p.muted),
                );
                ui.label(RichText::new("·").color(p.muted));
                ui.label(
                    RichText::new(format!(
                        "CPU {:.0}%  Disk {:.1} GB free",
                        app.telemetry.cpu_percent, app.telemetry.disk_free_gb
                    ))
                    .size(11.5)
                    .color(with_alpha(p.text, 210)),
                );
            });
        });
    });
}

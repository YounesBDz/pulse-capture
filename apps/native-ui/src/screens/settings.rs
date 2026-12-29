//! Screen H: SETTINGS — 7-Category Workspace (Video, Audio, Hotkeys, Storage, Overlay, Appearance, General).

use egui::{RichText, Ui};
use pulse_capture_core::settings::{self, AppSettings};

use crate::app::PulseNativeApp;
use crate::app::navigation::{NavRoute, SettingsCategory};
use crate::autostart;
use crate::components::buttons::{primary_button, secondary_button, segmented_tabs, toggle_switch};
use crate::components::cards::{panel_card, section_header, setting_row};
use crate::hotkeys::is_valid_hotkey;
use crate::icons::Icon;
use crate::sound::{SoundCue, play_cue};
use crate::theme::{Palette, THEME_PRESETS, sora, spacing, with_alpha};

pub fn render(app: &mut PulseNativeApp, ui: &mut Ui, p: Palette) {
    let labels: Vec<&str> = SettingsCategory::ALL.iter().map(|c| c.label()).collect();
    let sel = SettingsCategory::ALL
        .iter()
        .position(|&c| c == app.settings_category)
        .unwrap_or(0);
    if let Some(ni) = segmented_tabs(ui, "settings_cat_tabs", &labels, sel, p.primary, p) {
        app.settings_category = SettingsCategory::ALL[ni];
    }

    ui.add_space(spacing::MD);

    let mut changed = false;
    let mut video_changed = false;
    let mut hotkeys_apply = false;

    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        match app.settings_category {
            SettingsCategory::Video => {
                section_header(ui, "Video & Encoding", "", p);
                ui.add_space(spacing::SM);

                setting_row(
                    ui,
                    "Resolution",
                    "1080p and 720p use zero-copy D3D11 GPU hardware scaling on Windows.",
                    p,
                    |ui| {
                        let opts = ["Native", "1080p", "720p"];
                        let s = opts
                            .iter()
                            .position(|&r| r == app.settings.resolution)
                            .unwrap_or(0);
                        if let Some(ni) = segmented_tabs(ui, "set_res", &opts, s, p.primary, p) {
                            app.settings.resolution = opts[ni].into();
                            changed = true;
                            video_changed = true;
                        }
                    },
                );
                ui.add_space(spacing::SM);
                setting_row(
                    ui,
                    "Frame Rate",
                    "Match a clean divisor of your display refresh rate (60 FPS on 60 Hz, 120 FPS on 120/144/240 Hz).",
                    p,
                    |ui| {
                        let vals = [30u32, 60, 120];
                        let s = vals.iter().position(|&f| f == app.settings.fps).unwrap_or(1);
                        if let Some(ni) = segmented_tabs(
                            ui,
                            "set_fps",
                            &["30 FPS", "60 FPS", "120 FPS"],
                            s,
                            p.accent,
                            p,
                        ) {
                            app.settings.fps = vals[ni];
                            changed = true;
                            video_changed = true;
                        }
                    },
                );
                ui.add_space(spacing::SM);
                setting_row(
                    ui,
                    "Video Bitrate",
                    "Higher bitrates preserve fast-motion clarity (16–24 Mbps for 60 FPS, 30–50 Mbps for 120 FPS).",
                    p,
                    |ui| {
                        let sl = ui.add(
                            egui::Slider::new(&mut app.settings.bitrate_mbps, 4..=60)
                                .step_by(2.0)
                                .suffix(" Mbps"),
                        );
                        if sl.changed() {
                            changed = true;
                        }
                        if sl.drag_stopped() {
                            video_changed = true;
                        }
                    },
                );
                ui.add_space(spacing::SM);
                setting_row(
                    ui,
                    "Video Codec",
                    "H.265/HEVC offers higher quality per Mbps on Windows with automatic H.264 fallback.",
                    p,
                    |ui| {
                        let vals = ["h264", "hevc"];
                        let s = vals
                            .iter()
                            .position(|&c| c == app.settings.video_codec)
                            .unwrap_or(0);
                        if let Some(ni) = segmented_tabs(
                            ui,
                            "set_codec",
                            &["H.264 (AVC)", "H.265 (HEVC)"],
                            s,
                            p.primary,
                            p,
                        ) {
                            app.settings.video_codec = vals[ni].into();
                            changed = true;
                            video_changed = true;
                        }
                    },
                );
                ui.add_space(spacing::SM);
                setting_row(
                    ui,
                    "Encoder Backend",
                    "Choose Auto (recommended), NVIDIA NVENC, Hardware AMF/QSV, or Software H.264 fallback.",
                    p,
                    |ui| {
                        let vals = ["auto", "nvenc", "hw_mf", "software"];
                        let s = vals
                            .iter()
                            .position(|&e| e == app.settings.encoder_preference)
                            .unwrap_or(0);
                        if let Some(ni) = segmented_tabs(
                            ui,
                            "set_enc_pref",
                            &["Auto", "NVENC", "AMF/QSV", "Software"],
                            s,
                            p.accent,
                            p,
                        ) {
                            app.settings.encoder_preference = vals[ni].into();
                            changed = true;
                            video_changed = true;
                        }
                    },
                );
                ui.add_space(spacing::SM);
                setting_row(
                    ui,
                    "Encoder Quality Preset",
                    "Performance (lowest latency), Balanced (recommended), or Quality (highest detail).",
                    p,
                    |ui| {
                        let vals = ["performance", "balanced", "quality"];
                        let s = vals
                            .iter()
                            .position(|&pr| pr == app.settings.encoder_preset)
                            .unwrap_or(1);
                        if let Some(ni) = segmented_tabs(
                            ui,
                            "set_enc_preset",
                            &["Performance", "Balanced", "Quality"],
                            s,
                            p.primary,
                            p,
                        ) {
                            app.settings.encoder_preset = vals[ni].into();
                            changed = true;
                            video_changed = true;
                        }
                    },
                );
                ui.add_space(spacing::SM);
                setting_row(
                    ui,
                    "Crash-Safe Fragmented MP4 (fMP4)",
                    "Flushes playable 2-second GOP fragments to disk so clips survive crashes or power loss.",
                    p,
                    |ui| {
                        changed |= toggle_switch(
                            ui,
                            "set_fmp4",
                            &mut app.settings.crash_safe_fmp4,
                            p.success,
                            p,
                        );
                    },
                );
                ui.add_space(spacing::SM);
                setting_row(
                    ui,
                    "Desktop Capture",
                    "Turn off for Game-Only Privacy Mode so your desktop is never recorded.",
                    p,
                    |ui| {
                        if toggle_switch(
                            ui,
                            "set_desktop_cap",
                            &mut app.settings.desktop_capture_enabled,
                            p.primary,
                            p,
                        ) {
                            changed = true;
                            if !app.settings.desktop_capture_enabled
                                && app.engine.is_replay_active()
                            {
                                app.engine.stop_replay();
                                app.active_game_replay_hwnd = None;
                            }
                        }
                    },
                );
                ui.add_space(spacing::SM);
                setting_row(
                    ui,
                    "Auto-Start Instant Replay on Launch",
                    "Automatically arms the rolling replay buffer when Pulse Capture starts.",
                    p,
                    |ui| {
                        changed |= toggle_switch(
                            ui,
                            "set_auto_rep",
                            &mut app.settings.auto_start_replay,
                            p.accent,
                            p,
                        );
                    },
                );
            }
            SettingsCategory::Audio => {
                section_header(ui, "Audio & Notifications", "", p);
                ui.add_space(spacing::SM);
                setting_row(
                    ui,
                    "Notification Sounds",
                    "Plays short audio chimes on Record Start/Stop, Replay Save, Screenshot, and Bookmark.",
                    p,
                    |ui| {
                        ui.horizontal(|ui| {
                            if ui.small_button("Test Chime").clicked() {
                                play_cue(SoundCue::ReplaySaved, true);
                            }
                            changed |= toggle_switch(
                                ui,
                                "set_notif_snd",
                                &mut app.settings.notification_sounds,
                                p.primary,
                                p,
                            );
                        });
                    },
                );
                ui.add_space(spacing::MD);
                if secondary_button(
                    ui,
                    "set_go_mixer",
                    Some(Icon::Sliders),
                    "Open Audio Mixer (Devices, Volumes & 3-Track Routing)",
                    p.accent,
                    false,
                    34.0,
                    p,
                    "Configure Game, Discord, and Microphone channels",
                )
                .clicked()
                {
                    app.nav = NavRoute::AudioMixer;
                }
            }
            SettingsCategory::Hotkeys => {
                section_header(
                    ui,
                    "Global Hotkeys",
                    "Active system-wide even inside fullscreen games (click Apply after editing)",
                    p,
                );
                ui.add_space(spacing::SM);
                for (lbl, field) in [
                    ("Start / Stop Recording", &mut app.settings.hotkeys.toggle_record),
                    ("Save Instant Replay", &mut app.settings.hotkeys.save_replay),
                    ("Take Screenshot", &mut app.settings.hotkeys.screenshot),
                    ("Add Highlight Bookmark", &mut app.settings.hotkeys.bookmark),
                    ("Toggle Floating Overlay", &mut app.settings.hotkeys.toggle_overlay),
                ] {
                    setting_row(ui, lbl, "", p, |ui| {
                        ui.add(egui::TextEdit::singleline(field).desired_width(180.0));
                    });
                    ui.add_space(6.0);
                }
                ui.add_space(spacing::SM);
                if primary_button(
                    ui,
                    "set_apply_hk",
                    Some(Icon::Check),
                    "Apply Global Hotkeys",
                    p.primary,
                    34.0,
                    p,
                    "Validate and register updated global hotkeys",
                )
                .clicked()
                {
                    hotkeys_apply = true;
                    changed = true;
                }
            }
            SettingsCategory::Storage => {
                section_header(ui, "Storage & Clip Organization", "", p);
                ui.add_space(spacing::SM);
                ui.label(RichText::new("Recordings Output Folder").size(12.5).color(p.muted));
                ui.horizontal(|ui| {
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut app.settings.output_dir)
                                .desired_width((ui.available_width() - 100.0).max(200.0)),
                        )
                        .changed();
                    if ui.button("Browse...").clicked()
                        && let Some(dir) = settings::pick_folder_dialog("Select Recordings Folder")
                    {
                        app.settings.output_dir = dir;
                        changed = true;
                        app.refresh_clips();
                    }
                });
                ui.add_space(spacing::SM);
                ui.label(RichText::new("Instant Replay Folder").size(12.5).color(p.muted));
                ui.horizontal(|ui| {
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut app.settings.replay_output_dir)
                                .desired_width((ui.available_width() - 100.0).max(200.0)),
                        )
                        .changed();
                    if ui.button("Browse...").clicked()
                        && let Some(dir) = settings::pick_folder_dialog("Select Replay Folder")
                    {
                        app.settings.replay_output_dir = dir;
                        changed = true;
                        app.refresh_clips();
                    }
                });
                ui.add_space(spacing::MD);
                setting_row(
                    ui,
                    "Per-Game Subfolders",
                    "Saves clips neatly inside <GameName>/<GameName>_YYYY-MM-DD_HH-MM-SS.mp4.",
                    p,
                    |ui| {
                        changed |= toggle_switch(
                            ui,
                            "set_game_sub",
                            &mut app.settings.per_game_subfolders,
                            p.primary,
                            p,
                        );
                    },
                );
                ui.add_space(spacing::SM);
                setting_row(
                    ui,
                    "Max Storage Auto-Cap",
                    "Deletes oldest unstarred clips when exceeded (0 = Unlimited). Starred favorites are protected.",
                    p,
                    |ui| {
                        changed |= ui
                            .add(
                                egui::Slider::new(&mut app.settings.max_storage_gb, 0..=500)
                                    .step_by(10.0)
                                    .suffix(" GB"),
                            )
                            .changed();
                    },
                );
            }
            SettingsCategory::Overlay => {
                section_header(ui, "Overlay Preferences", "", p);
                ui.add_space(spacing::SM);
                ui.label(
                    RichText::new(
                        "Change HUD corner, size, FPS mode, and telemetry in the Overlay tab.",
                    )
                    .size(12.5)
                    .color(p.muted),
                );
                ui.add_space(spacing::SM);
                if secondary_button(
                    ui,
                    "set_go_ov",
                    Some(Icon::Overlay),
                    "Open Overlay Settings",
                    p.primary,
                    false,
                    34.0,
                    p,
                    "Open Overlay screen",
                )
                .clicked()
                {
                    app.nav = NavRoute::Overlay;
                }
            }
            SettingsCategory::Appearance => {
                section_header(
                    ui,
                    "Appearance & Color Themes",
                    "Pick a color theme. Changes apply right away.",
                    p,
                );
                ui.add_space(spacing::SM);

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::splat(10.0);
                    for &(key, label, desc, swatch) in THEME_PRESETS {
                        let selected = app.settings.theme.eq_ignore_ascii_case(key);
                        let resp = egui::Frame::new()
                            .fill(swatch.surface)
                            .stroke(egui::Stroke::new(
                                if selected { 2.0 } else { 1.0 },
                                if selected {
                                    swatch.primary
                                } else {
                                    swatch.border
                                },
                            ))
                            .corner_radius(egui::CornerRadius::same(spacing::RADIUS_MD))
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.set_min_width(172.0);
                                ui.horizontal(|ui| {
                                    for c in [swatch.bg, swatch.primary, swatch.accent, swatch.success]
                                    {
                                        let (r, _) = ui.allocate_exact_size(
                                            egui::Vec2::splat(12.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(r.center(), 5.5, c);
                                    }
                                    if selected {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new("ACTIVE")
                                                        .size(9.5)
                                                        .strong()
                                                        .color(swatch.primary),
                                                );
                                            },
                                        );
                                    }
                                });
                                ui.add_space(6.0);
                                ui.label(RichText::new(label).font(sora(13.0)).color(swatch.text));
                                ui.label(
                                    RichText::new(desc)
                                        .size(11.0)
                                        .color(with_alpha(swatch.muted, 220)),
                                );
                            })
                            .response
                            .interact(egui::Sense::click());
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            app.settings.theme = key.into();
                            changed = true;
                        }
                    }
                });

                ui.add_space(spacing::MD);
                setting_row(
                    ui,
                    "Compact Navigation Sidebar",
                    "Collapse the sidebar to icons only.",
                    p,
                    |ui| {
                        let _ = toggle_switch(
                            ui,
                            "set_sb_col",
                            &mut app.sidebar_collapsed,
                            p.accent,
                            p,
                        );
                    },
                );
            }
            SettingsCategory::General => {
                section_header(ui, "General & Startup", "", p);
                ui.add_space(spacing::SM);
                setting_row(
                    ui,
                    "Start with Windows",
                    "Launch Pulse Capture automatically when you log into Windows.",
                    p,
                    |ui| {
                        if toggle_switch(
                            ui,
                            "set_win_start",
                            &mut app.settings.start_with_windows,
                            p.success,
                            p,
                        ) {
                            match autostart::set_enabled(
                                app.settings.start_with_windows,
                                app.settings.start_minimized_to_tray,
                            ) {
                                Ok(()) => {
                                    changed = true;
                                    app.push_toast(
                                        if app.settings.start_with_windows {
                                            "Windows Startup enabled"
                                        } else {
                                            "Windows Startup disabled"
                                        },
                                        "",
                                        p.success,
                                    );
                                }
                                Err(e) => {
                                    app.settings.start_with_windows = autostart::is_enabled();
                                    app.push_toast("Startup toggle failed", e, p.recording);
                                }
                            }
                        }
                    },
                );
                if app.settings.start_with_windows {
                    ui.add_space(spacing::SM);
                    setting_row(
                        ui,
                        "Start Minimized to Tray",
                        "Starts silently in the system tray (--minimized).",
                        p,
                        |ui| {
                            if toggle_switch(
                                ui,
                                "set_start_min",
                                &mut app.settings.start_minimized_to_tray,
                                p.accent,
                                p,
                            ) {
                                let _ = autostart::set_enabled(
                                    true,
                                    app.settings.start_minimized_to_tray,
                                );
                                changed = true;
                            }
                        },
                    );
                }
                ui.add_space(spacing::MD);
                if secondary_button(
                    ui,
                    "set_wizard",
                    Some(Icon::Refresh),
                    "Run First-Run Setup Wizard",
                    p.accent,
                    false,
                    32.0,
                    p,
                    "Re-open hardware check and 3s test recording wizard",
                )
                .clicked()
                {
                    app.test_rec_result = None;
                    app.show_first_run = true;
                }
            }
        }

        ui.add_space(spacing::MD);
        ui.separator();
        ui.add_space(spacing::SM);

        // Footer: Save + Reset with inline confirmation
        ui.horizontal(|ui| {
            if primary_button(
                ui,
                "set_save_all",
                Some(Icon::Check),
                "Save Settings",
                p.success,
                34.0,
                p,
                "Validate and save settings to disk",
            )
            .clicked()
            {
                app.settings = app.settings.clone().sanitized();
                match app.settings.save() {
                    Ok(()) => app.push_toast(
                        "Settings saved",
                        AppSettings::config_path().to_string_lossy().into_owned(),
                        p.success,
                    ),
                    Err(e) => app.push_toast("Save failed", e.to_string(), p.recording),
                }
            }
            ui.add_space(spacing::SM);
            if app.confirm_reset_settings {
                if primary_button(
                    ui,
                    "set_reset_yes",
                    Some(Icon::Refresh),
                    "Confirm Reset?",
                    p.recording,
                    34.0,
                    p,
                    "Restore default settings",
                )
                .clicked()
                {
                    app.confirm_reset_settings = false;
                    app.settings = AppSettings {
                        first_run_complete: true,
                        ..Default::default()
                    };
                    app.save_settings();
                    app.restart_hotkeys();
                    app.restart_replay_if_active(p);
                    app.refresh_clips();
                    app.push_toast("Settings reset", "Restored defaults", p.accent);
                }
                if ui.button("Cancel").clicked() {
                    app.confirm_reset_settings = false;
                }
            } else if secondary_button(
                ui,
                "set_reset",
                Some(Icon::Refresh),
                "Reset to Defaults",
                p.warning,
                false,
                34.0,
                p,
                "Reset all settings to defaults",
            )
            .clicked()
            {
                app.confirm_reset_settings = true;
            }
        });
    });

    if changed {
        app.save_settings();
    }
    if video_changed {
        app.restart_replay_if_active(p);
    }
    if hotkeys_apply {
        let hk = &app.settings.hotkeys;
        let invalid = [
            ("Record", hk.toggle_record.as_str()),
            ("Save Replay", hk.save_replay.as_str()),
            ("Screenshot", hk.screenshot.as_str()),
            ("Bookmark", hk.bookmark.as_str()),
            ("Overlay", hk.toggle_overlay.as_str()),
        ]
        .into_iter()
        .find(|(_, v)| !is_valid_hotkey(v));
        if let Some((name, bad)) = invalid {
            app.push_toast(
                "Invalid hotkey",
                format!("{name} hotkey '{bad}' is not recognized (e.g. Alt+F9)"),
                p.recording,
            );
        } else {
            app.restart_hotkeys();
            app.push_toast("Global hotkeys updated", "Active system-wide", p.success);
        }
    }
}

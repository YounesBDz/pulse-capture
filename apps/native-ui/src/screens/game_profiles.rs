//! Screen F: GAME PROFILES — Per-Game Capture Presets backed by real foreground detection.

use egui::{RichText, Ui, Vec2};
use pulse_capture_core::settings::GameProfile;

use crate::app::PulseNativeApp;
use crate::components::buttons::{primary_button, secondary_button, segmented_tabs, toggle_switch};
use crate::components::cards::{elevated_card, empty_state, panel_card, section_header};
use crate::icons::Icon;
use crate::theme::{Palette, sora, spacing};

pub fn render(app: &mut PulseNativeApp, ui: &mut Ui, p: Palette) {
    // 1. Live Detected Game Banner (uses real `game_detect::detect_foreground_game()` on Windows)
    let detected_snapshot = app.detected_game.clone();
    let mut add_detected: Option<(String, String)> = None;
    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.vertical(|ui| {
                    section_header(ui, "Active Foreground Game", "", p);
                    ui.add_space(4.0);
                    if let Some(ref game) = detected_snapshot {
                        ui.label(
                            RichText::new(format!("{}  ({})", game.title, game.exe_name))
                                .size(13.0)
                                .strong()
                                .color(p.success),
                        );
                    } else {
                        let msg = if cfg!(windows) {
                            "No fullscreen or known game currently focused. Focus a game or add a profile manually below."
                        } else {
                            "Automatic foreground game detection is currently supported on Windows; you can still create and apply manual profiles below."
                        };
                        ui.label(RichText::new(msg).size(12.0).color(p.muted));
                    }
                });
            },
            |ui| {
                if let Some(ref game) = detected_snapshot
                    && primary_button(
                        ui,
                        "gp_add_detected",
                        Some(Icon::Gamepad),
                        "Save Profile for Game",
                        p.primary,
                        34.0,
                        p,
                        "Create a capture profile from the detected game",
                    )
                    .clicked()
                {
                    add_detected = Some((game.title.clone(), game.exe_name.clone()));
                }
            },
        );
    });
    if let Some((title, exe)) = add_detected {
        app.add_or_select_game_profile(title, exe, p);
    }

    ui.add_space(spacing::MD);

    // 2. Add Custom Game Profile Row
    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_header(
            ui,
            "Create Game Profile",
            "Snapshot current or custom capture settings",
            p,
        );
        ui.add_space(spacing::SM);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(spacing::SM);
            ui.add(
                egui::TextEdit::singleline(&mut app.new_profile_name)
                    .hint_text("Game Name (e.g. Valorant)")
                    .desired_width(200.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut app.new_profile_exe)
                    .hint_text("Executable (e.g. VALORANT-Win64-Shipping.exe)")
                    .desired_width(260.0),
            );
            if primary_button(
                ui,
                "gp_create",
                Some(Icon::Check),
                "Add Profile",
                p.primary,
                32.0,
                p,
                "Add a new per-game capture profile",
            )
            .clicked()
            {
                let name = app.new_profile_name.trim().to_string();
                let exe = app.new_profile_exe.trim().to_string();
                if name.is_empty() {
                    app.push_toast(
                        "Profile name required",
                        "Enter a game name first",
                        p.warning,
                    );
                } else {
                    app.add_or_select_game_profile(name, exe, p);
                    app.new_profile_name.clear();
                    app.new_profile_exe.clear();
                }
            }
        });
    });

    ui.add_space(spacing::MD);

    // 3. Saved Profiles List + Editor
    if app.settings.game_profiles.is_empty() {
        empty_state(
            ui,
            Icon::Gamepad,
            "No game profiles yet",
            "Create a profile above to customize FPS, bitrate, codec, replay duration, and audio routing per game.",
            p,
        );
        return;
    }

    let mut delete_idx: Option<usize> = None;
    let mut apply_idx: Option<usize> = None;
    let mut modified = false;

    for idx in 0..app.settings.game_profiles.len() {
        let prof = &mut app.settings.game_profiles[idx];
        panel_card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Sides::new().show(
                ui,
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&prof.name).font(sora(15.0)).color(p.text));
                        if !prof.exe_name.is_empty() {
                            ui.label(
                                RichText::new(format!("({})", prof.exe_name))
                                    .size(11.5)
                                    .color(p.muted),
                            );
                        }
                    });
                },
                |ui| {
                    ui.horizontal(|ui| {
                        if cfg!(windows) {
                            modified |= toggle_switch(
                                ui,
                                &format!("gp_auto_{idx}"),
                                &mut prof.auto_apply,
                                p.success,
                                p,
                            );
                            ui.label(RichText::new("Auto").size(11.5).color(p.muted));
                        }
                        if secondary_button(
                            ui,
                            &format!("gp_apply_{idx}"),
                            Some(Icon::Check),
                            "Apply Now",
                            p.primary,
                            false,
                            28.0,
                            p,
                            "Apply this profile to Capture Studio now",
                        )
                        .clicked()
                        {
                            apply_idx = Some(idx);
                        }
                        if secondary_button(
                            ui,
                            &format!("gp_del_{idx}"),
                            Some(Icon::Trash),
                            "Delete",
                            p.recording,
                            false,
                            28.0,
                            p,
                            "Delete profile",
                        )
                        .clicked()
                        {
                            delete_idx = Some(idx);
                        }
                    });
                },
            );

            ui.add_space(spacing::SM);
            elevated_card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(spacing::SM);

                    let fps_vals = [30u32, 60, 120];
                    let f_sel = fps_vals.iter().position(|&f| f == prof.fps).unwrap_or(1);
                    if let Some(ni) = segmented_tabs(
                        ui,
                        &format!("gp_fps_{idx}"),
                        &["30 FPS", "60 FPS", "120 FPS"],
                        f_sel,
                        p.accent,
                        p,
                    ) {
                        prof.fps = fps_vals[ni];
                        modified = true;
                    }

                    let codecs = ["h264", "hevc"];
                    let c_sel = codecs
                        .iter()
                        .position(|&c| c == prof.video_codec)
                        .unwrap_or(0);
                    if let Some(ni) = segmented_tabs(
                        ui,
                        &format!("gp_codec_{idx}"),
                        &["H.264", "HEVC"],
                        c_sel,
                        p.primary,
                        p,
                    ) {
                        prof.video_codec = codecs[ni].into();
                        modified = true;
                    }

                    modified |= ui
                        .add(
                            egui::Slider::new(&mut prof.bitrate_mbps, 4..=60)
                                .step_by(2.0)
                                .suffix(" Mbps")
                                .text("Bitrate"),
                        )
                        .changed();

                    modified |= ui
                        .add(
                            egui::Slider::new(&mut prof.replay_seconds, 30..=600)
                                .step_by(30.0)
                                .suffix("s")
                                .text("Replay"),
                        )
                        .changed();
                });

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    modified |= ui
                        .checkbox(&mut prof.game_audio_only, "Game-Only Audio")
                        .changed();
                    modified |= ui
                        .checkbox(&mut prof.discord_audio_track, "Discord Track")
                        .changed();
                    modified |= ui
                        .checkbox(&mut prof.separate_audio_tracks, "Separate Tracks")
                        .changed();
                });
            });
        });
        ui.add_space(spacing::SM);
    }

    if let Some(idx) = apply_idx {
        let prof: GameProfile = app.settings.game_profiles[idx].clone();
        app.apply_game_profile(&prof, p);
    }
    if let Some(idx) = delete_idx {
        let removed = app.settings.game_profiles.remove(idx);
        app.save_settings();
        app.push_toast("Profile deleted", removed.name, p.accent);
    } else if modified {
        app.save_settings();
    }
}

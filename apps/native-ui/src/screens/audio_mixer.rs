//! Screen E: AUDIO MIXER — Dedicated 3-Channel Studio Mixer (Game, Discord/Voice, Microphone).

use egui::{RichText, Ui};
use pulse_capture_core::audio::wasapi::enumerate_audio_devices;

use crate::app::PulseNativeApp;
use crate::components::buttons::{secondary_button, toggle_switch};
use crate::components::cards::{elevated_card, panel_card, section_header, setting_row};
use crate::components::telemetry::{paint_audio_waveform, paint_progress_bar};
use crate::icons::{Icon, paint_icon};
use crate::sound::{SoundCue, play_cue};
use crate::theme::{Palette, sora, spacing};

pub fn render(app: &mut PulseNativeApp, ui: &mut Ui, p: Palette) {
    let time = ui.input(|i| i.time);
    let mut changed = false;

    // Header + Refresh Devices + Sample Rate Badge
    egui::Sides::new().show(
        ui,
        |ui| {
            section_header(
                ui,
                "Audio Mixer",
                "48 kHz · Stereo · 192 kbps AAC-LC · Drift-Locked",
                p,
            );
        },
        |ui| {
            ui.horizontal(|ui| {
                if secondary_button(
                    ui,
                    "am_test_chime",
                    Some(Icon::Volume),
                    "Test Chime",
                    p.accent,
                    false,
                    30.0,
                    p,
                    "Play notification sound chime",
                )
                .clicked()
                {
                    play_cue(SoundCue::ReplaySaved, true);
                }
                if secondary_button(
                    ui,
                    "am_refresh_dev",
                    Some(Icon::Refresh),
                    "Refresh Devices",
                    p.primary,
                    false,
                    30.0,
                    p,
                    "Re-scan audio output and microphone devices",
                )
                .clicked()
                {
                    app.output_audio_devices = enumerate_audio_devices(false);
                    app.mic_audio_devices = enumerate_audio_devices(true);
                    app.push_toast("Audio devices refreshed", "", p.accent);
                }
            });
        },
    );

    ui.add_space(spacing::MD);

    // Master Live Audio Waveform
    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        paint_audio_waveform(
            ui,
            &app.audio_wave_bars,
            app.record_visual_state(),
            app.telemetry.replay_active,
            app.engine.audio_meter_available(),
            time,
            p,
        );
    });

    ui.add_space(spacing::MD);

    // 3 Channel Strips (Responsive: 3 columns on >= 880px, stacked below)
    let live_lvl = app.engine.audio_level();
    let meter_ok = app.engine.audio_meter_available();
    let wide = ui.available_width() >= 880.0;

    if wide {
        ui.columns(3, |cols| {
            changed |= render_game_channel(app, &mut cols[0], live_lvl, meter_ok, p);
            changed |= render_discord_channel(app, &mut cols[1], live_lvl, meter_ok, p);
            changed |= render_mic_channel(app, &mut cols[2], live_lvl, meter_ok, p);
        });
    } else {
        changed |= render_game_channel(app, ui, live_lvl, meter_ok, p);
        ui.add_space(spacing::SM);
        changed |= render_discord_channel(app, ui, live_lvl, meter_ok, p);
        ui.add_space(spacing::SM);
        changed |= render_mic_channel(app, ui, live_lvl, meter_ok, p);
    }

    ui.add_space(spacing::MD);

    // Multi-Track & Isolation Configuration Card
    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_header(ui, "Track Routing & Isolation", "", p);
        ui.add_space(spacing::SM);

        setting_row(
            ui,
            "Separate Multi-Track MP4 Audio",
            "Writes Track 1 (Game/System), Track 2 (Discord/Voice), and Track 3 (Mic) independently for DaVinci Resolve or Premiere.",
            p,
            |ui| {
                changed |= toggle_switch(
                    ui,
                    "am_sep_tracks",
                    &mut app.settings.separate_audio_tracks,
                    p.primary,
                    p,
                );
            },
        );
        ui.add_space(spacing::SM);
        ui.separator();
        ui.add_space(spacing::SM);
        setting_row(
            ui,
            "Game-Only Audio Isolation (Per-App WASAPI)",
            "Captures only the targeted game window's audio on Windows 10 2004+ / 11, excluding Spotify and browsers.",
            p,
            |ui| {
                changed |= toggle_switch(
                    ui,
                    "am_game_only_audio",
                    &mut app.settings.game_audio_only,
                    p.accent,
                    p,
                );
            },
        );
        ui.add_space(spacing::SM);
        ui.separator();
        ui.add_space(spacing::SM);
        setting_row(
            ui,
            "Microphone Noise Gate",
            "Attenuates background keyboard and fan hum below -42 dBFS when you are not speaking.",
            p,
            |ui| {
                changed |= toggle_switch(
                    ui,
                    "am_mic_gate",
                    &mut app.settings.mic_noise_gate,
                    p.success,
                    p,
                );
            },
        );
    });

    if changed {
        app.save_settings();
    }
}

fn render_game_channel(
    app: &mut PulseNativeApp,
    ui: &mut Ui,
    live_lvl: f32,
    meter_ok: bool,
    p: Palette,
) -> bool {
    let mut changed = false;
    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    paint_icon(ui, Icon::Volume, 16.0, p.accent);
                    ui.label(
                        RichText::new("Game / System")
                            .font(sora(14.0))
                            .color(p.text),
                    );
                });
            },
            |ui| {
                changed |= toggle_switch(
                    ui,
                    "am_sys_on",
                    &mut app.settings.audio_loopback,
                    p.accent,
                    p,
                );
            },
        );
        ui.add_space(spacing::SM);
        let gain_frac = if app.settings.audio_loopback {
            (live_lvl * (app.settings.system_volume_pct as f32 / 100.0)).min(1.0)
        } else {
            0.0
        };
        paint_progress_bar(
            ui,
            if meter_ok { gain_frac } else { 0.0 },
            if app.settings.audio_loopback {
                p.accent
            } else {
                p.muted
            },
            7.0,
            p,
        );
        ui.add_space(spacing::SM);
        changed |= ui
            .add_enabled(
                app.settings.audio_loopback,
                egui::Slider::new(&mut app.settings.system_volume_pct, 0..=200)
                    .step_by(5.0)
                    .suffix("%")
                    .text("Volume"),
            )
            .changed();
        ui.add_space(spacing::SM);
        let sel_name = app
            .settings
            .output_audio_device_id
            .as_deref()
            .and_then(|id| {
                app.output_audio_devices
                    .iter()
                    .find(|d| d.id == id)
                    .map(|d| d.name.as_str())
            })
            .unwrap_or("Default Output");
        egui::ComboBox::from_id_salt("am_out_dev")
            .width(ui.available_width())
            .selected_text(sel_name)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(
                        app.settings.output_audio_device_id.is_none(),
                        "Default Output",
                    )
                    .clicked()
                {
                    app.settings.output_audio_device_id = None;
                    changed = true;
                }
                for dev in &app.output_audio_devices {
                    let act =
                        app.settings.output_audio_device_id.as_deref() == Some(dev.id.as_str());
                    if ui.selectable_label(act, &dev.name).clicked() {
                        app.settings.output_audio_device_id = Some(dev.id.clone());
                        changed = true;
                    }
                }
            });
    });
    changed
}

fn render_discord_channel(
    app: &mut PulseNativeApp,
    ui: &mut Ui,
    live_lvl: f32,
    meter_ok: bool,
    p: Palette,
) -> bool {
    let mut changed = false;
    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    paint_icon(ui, Icon::Volume, 16.0, p.primary);
                    ui.label(
                        RichText::new("Discord / Voice")
                            .font(sora(14.0))
                            .color(p.text),
                    );
                });
            },
            |ui| {
                changed |= toggle_switch(
                    ui,
                    "am_disc_on",
                    &mut app.settings.discord_audio_track,
                    p.primary,
                    p,
                );
            },
        );
        ui.add_space(spacing::SM);
        let gain_frac = if app.settings.discord_audio_track {
            (live_lvl * 0.7 * (app.settings.discord_volume_pct as f32 / 100.0)).min(1.0)
        } else {
            0.0
        };
        paint_progress_bar(
            ui,
            if meter_ok { gain_frac } else { 0.0 },
            if app.settings.discord_audio_track {
                p.primary
            } else {
                p.muted
            },
            7.0,
            p,
        );
        ui.add_space(spacing::SM);
        changed |= ui
            .add_enabled(
                app.settings.discord_audio_track,
                egui::Slider::new(&mut app.settings.discord_volume_pct, 0..=200)
                    .step_by(5.0)
                    .suffix("%")
                    .text("Volume"),
            )
            .changed();
        ui.add_space(spacing::SM);
        elevated_card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(
                    "Auto-targets Discord, Vesktop, and TeamSpeak via Process Loopback (Windows).",
                )
                .size(11.0)
                .color(p.muted),
            );
        });
    });
    changed
}

fn render_mic_channel(
    app: &mut PulseNativeApp,
    ui: &mut Ui,
    live_lvl: f32,
    meter_ok: bool,
    p: Palette,
) -> bool {
    let mut changed = false;
    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    paint_icon(ui, Icon::Mic, 16.0, p.success);
                    ui.label(RichText::new("Microphone").font(sora(14.0)).color(p.text));
                });
            },
            |ui| {
                changed |=
                    toggle_switch(ui, "am_mic_on", &mut app.settings.audio_mic, p.success, p);
            },
        );
        ui.add_space(spacing::SM);
        let gain_frac = if app.settings.audio_mic {
            (live_lvl * (app.settings.mic_volume_pct as f32 / 100.0)).min(1.0)
        } else {
            0.0
        };
        paint_progress_bar(
            ui,
            if meter_ok { gain_frac } else { 0.0 },
            if app.settings.audio_mic {
                p.success
            } else {
                p.muted
            },
            7.0,
            p,
        );
        ui.add_space(spacing::SM);
        changed |= ui
            .add_enabled(
                app.settings.audio_mic,
                egui::Slider::new(&mut app.settings.mic_volume_pct, 0..=200)
                    .step_by(5.0)
                    .suffix("%")
                    .text("Gain"),
            )
            .changed();
        ui.add_space(spacing::SM);
        let sel_mic = app
            .settings
            .mic_audio_device_id
            .as_deref()
            .and_then(|id| {
                app.mic_audio_devices
                    .iter()
                    .find(|d| d.id == id)
                    .map(|d| d.name.as_str())
            })
            .unwrap_or("Default Microphone");
        egui::ComboBox::from_id_salt("am_mic_dev")
            .width(ui.available_width())
            .selected_text(sel_mic)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(
                        app.settings.mic_audio_device_id.is_none(),
                        "Default Microphone",
                    )
                    .clicked()
                {
                    app.settings.mic_audio_device_id = None;
                    changed = true;
                }
                for dev in &app.mic_audio_devices {
                    let act = app.settings.mic_audio_device_id.as_deref() == Some(dev.id.as_str());
                    if ui.selectable_label(act, &dev.name).clicked() {
                        app.settings.mic_audio_device_id = Some(dev.id.clone());
                        changed = true;
                    }
                }
            });
    });
    changed
}

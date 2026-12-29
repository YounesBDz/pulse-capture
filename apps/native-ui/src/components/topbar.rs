//! Clean top command header with screen title, live session status, and quick actions.

use egui::{Frame, Margin, RichText, Stroke, Ui};

use crate::app::navigation::NavRoute;
use crate::components::buttons::{icon_button, secondary_button, status_pill};
use crate::icons::Icon;
use crate::theme::{Palette, RecordVisualState, sora, spacing};

pub struct TopbarAction {
    pub screenshot: bool,
    pub toggle_overlay: bool,
    pub toggle_theme: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn render_topbar(
    ui: &mut Ui,
    route: NavRoute,
    rec_state: RecordVisualState,
    replay_active: bool,
    elapsed_str: &str,
    overlay_pinned: bool,
    dark: bool,
    ss_hotkey: &str,
    ov_hotkey: &str,
    time: f64,
    p: Palette,
) -> TopbarAction {
    let mut act = TopbarAction {
        screenshot: false,
        toggle_overlay: false,
        toggle_theme: false,
    };

    egui::Panel::top("pulse_topbar")
        .exact_size(spacing::TOPBAR_H)
        .frame(
            Frame::new()
                .fill(p.sidebar)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::symmetric(20, 10)),
        )
        .show(ui, |ui| {
            egui::Sides::new().show(
                ui,
                |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.label(RichText::new(route.label()).font(sora(17.0)).color(p.text));
                        ui.add_space(10.0);
                        match rec_state {
                            RecordVisualState::Recording => {
                                status_pill(
                                    ui,
                                    &format!("REC  {elapsed_str}"),
                                    p.recording,
                                    true,
                                    time,
                                );
                            }
                            RecordVisualState::Paused => {
                                status_pill(
                                    ui,
                                    &format!("PAUSED  {elapsed_str}"),
                                    p.warning,
                                    false,
                                    time,
                                );
                            }
                            RecordVisualState::Idle if replay_active => {
                                status_pill(ui, "REPLAY ARMED", p.accent, false, time);
                            }
                            RecordVisualState::Idle => {
                                ui.label(RichText::new(route.subtitle()).size(12.0).color(p.muted));
                            }
                        }
                    });
                },
                |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = spacing::SM;
                        if secondary_button(
                            ui,
                            "tb_ss",
                            Some(Icon::Camera),
                            "Screenshot",
                            p.accent,
                            false,
                            32.0,
                            p,
                            &format!("Capture PNG screenshot ({ss_hotkey})"),
                        )
                        .clicked()
                        {
                            act.screenshot = true;
                        }
                        if secondary_button(
                            ui,
                            "tb_ov",
                            Some(Icon::Overlay),
                            if overlay_pinned {
                                "Overlay On"
                            } else {
                                "Overlay"
                            },
                            p.primary,
                            overlay_pinned,
                            32.0,
                            p,
                            &format!("Toggle floating overlay ({ov_hotkey})"),
                        )
                        .clicked()
                        {
                            act.toggle_overlay = true;
                        }
                        if icon_button(
                            ui,
                            "tb_theme",
                            if dark { Icon::Sun } else { Icon::Moon },
                            p.primary,
                            false,
                            32.0,
                            p,
                            "Cycle color theme (Midnight, Obsidian, OLED, Crimson, Light)",
                        )
                        .clicked()
                        {
                            act.toggle_theme = true;
                        }
                    });
                },
            );
        });

    act
}

//! Screen D: CLIP EDITOR — Integrated Native Video Preview, Timeline, Bookmarks & Lossless Trim.

use std::path::PathBuf;

use egui::{
    Color32, CornerRadius, Frame, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use pulse_capture_core::gallery::ClipItem;
use pulse_capture_core::trim::trim_mp4_lossless;

use crate::app::navigation::NavRoute;
use crate::app::{
    PulseNativeApp, file_name_only, format_bytes, format_duration, open_with_explorer,
};
use crate::components::buttons::{primary_button, secondary_button};
use crate::components::cards::{elevated_card, empty_state, panel_card, section_header};
use crate::icons::Icon;
use crate::theme::{Palette, sora, spacing, with_alpha};

pub fn render(app: &mut PulseNativeApp, ui: &mut Ui, p: Palette) {
    let ctx = ui.ctx().clone();

    // If no clip is loaded yet, offer a clean clip picker from recent videos
    let Some(clip) = app.preview_clip.clone() else {
        empty_state(
            ui,
            Icon::Scissors,
            "No clip loaded in Clip Editor",
            "Select a recording from your Library or pick a recent clip below to preview, scrub, and trim losslessly.",
            p,
        );
        ui.add_space(spacing::MD);
        let videos: Vec<ClipItem> = app
            .clips
            .iter()
            .filter(|c| c.kind == "video")
            .take(6)
            .cloned()
            .collect();
        if !videos.is_empty() {
            section_header(ui, "Recent Videos", "Click to load into Clip Editor", p);
            ui.add_space(spacing::SM);
            let mut chosen: Option<ClipItem> = None;
            for v in &videos {
                elevated_card(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::Sides::new().show(
                        ui,
                        |ui| {
                            ui.label(RichText::new(&v.name).strong().color(p.text));
                            ui.label(
                                RichText::new(format!(
                                    "{}{}",
                                    format_bytes(v.size_bytes),
                                    v.duration_sec
                                        .map(|d| format!(" · {}", format_duration(d)))
                                        .unwrap_or_default()
                                ))
                                .size(11.5)
                                .color(p.muted),
                            );
                        },
                        |ui| {
                            if secondary_button(
                                ui,
                                &format!("ce_load_{}", v.path),
                                Some(Icon::Play),
                                "Open",
                                p.primary,
                                false,
                                28.0,
                                p,
                                "Load clip into editor",
                            )
                            .clicked()
                            {
                                chosen = Some(v.clone());
                            }
                        },
                    );
                });
                ui.add_space(6.0);
            }
            if let Some(c) = chosen {
                app.open_in_clip_editor(c);
            }
        }
        return;
    };

    // Header Bar
    egui::Sides::new().show(
        ui,
        |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&clip.name).font(sora(16.0)).color(p.text));
                ui.add_space(spacing::SM);
                let meta = format!(
                    "{}{}",
                    format_bytes(clip.size_bytes),
                    clip.width
                        .zip(clip.height)
                        .map(|(w, h)| format!(" · {w}×{h}"))
                        .unwrap_or_default()
                );
                ui.label(RichText::new(meta).size(12.0).color(p.muted));
            });
        },
        |ui| {
            ui.horizontal(|ui| {
                if secondary_button(
                    ui,
                    "ce_ext",
                    Some(Icon::Play),
                    "OS Player",
                    p.accent,
                    false,
                    30.0,
                    p,
                    "Open clip in external Windows/Linux media player",
                )
                .clicked()
                {
                    open_with_explorer(&clip.path);
                }
                if secondary_button(
                    ui,
                    "ce_back_lib",
                    Some(Icon::Gallery),
                    "Library",
                    p.primary,
                    false,
                    30.0,
                    p,
                    "Return to media library",
                )
                .clicked()
                {
                    app.nav = NavRoute::Library;
                }
            });
        },
    );

    ui.add_space(spacing::SM);

    // Large Video / Image Preview Viewport
    let media_w = ui.available_width();
    let media_h = (media_w * 0.44).clamp(240.0, 440.0);
    let media_size = Vec2::new(media_w, media_h);
    Frame::new()
        .fill(Color32::BLACK)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(spacing::RADIUS_LG))
        .show(ui, |ui| {
            ui.set_min_size(media_size);
            ui.set_max_size(media_size);
            let err_opt = app.video_player.as_ref().and_then(|vp| vp.error_message());
            let tex_opt = if let Some(ref mut vp) = app.video_player {
                vp.update_texture(&ctx).cloned()
            } else {
                app.thumbs.get(&clip.path).cloned()
            };
            if let Some(tex) = tex_opt {
                ui.centered_and_justified(|ui| {
                    ui.add(
                        egui::Image::new(&tex)
                            .max_size(media_size)
                            .corner_radius(spacing::RADIUS_MD as f32),
                    );
                });
            } else if let Some(err) = err_opt {
                ui.vertical_centered(|ui| {
                    ui.add_space(media_h * 0.36);
                    ui.label(
                        RichText::new("Preview Decoder Unavailable")
                            .font(sora(14.5))
                            .color(p.warning),
                    );
                    ui.add_space(6.0);
                    ui.label(RichText::new(err).size(12.0).color(p.muted));
                });
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new("Loading media stream...").color(p.muted));
                });
            }
        });

    ui.add_space(spacing::MD);

    let mut trim_req: Option<(String, f64, f64)> = None;
    let mut copy_req: Option<String> = None;
    let mut discord_req: Option<String> = None;

    if let Some(ref mut vp) = app.video_player {
        let dur = vp.duration_sec.max(0.2);
        app.trim_end = app.trim_end.clamp(0.2, dur);
        app.trim_start = app.trim_start.clamp(0.0, (app.trim_end - 0.2).max(0.0));

        panel_card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Transport + Frame Navigation Controls
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(spacing::SM);
                if primary_button(
                    ui,
                    "ce_play_pause",
                    Some(if vp.playing { Icon::Pause } else { Icon::Play }),
                    if vp.playing { "Pause" } else { "Play" },
                    p.primary,
                    34.0,
                    p,
                    "Play / Pause (Space)",
                )
                .clicked()
                {
                    vp.toggle_play();
                }

                if secondary_button(
                    ui,
                    "ce_step_back",
                    None,
                    "-1f",
                    p.accent,
                    false,
                    34.0,
                    p,
                    "Step backward one frame (~33 ms)",
                )
                .clicked()
                {
                    vp.playing = false;
                    vp.seek((vp.current_sec - 1.0 / 30.0).max(0.0));
                }
                if secondary_button(
                    ui,
                    "ce_step_fwd",
                    None,
                    "+1f",
                    p.accent,
                    false,
                    34.0,
                    p,
                    "Step forward one frame (~33 ms)",
                )
                .clicked()
                {
                    vp.playing = false;
                    vp.seek((vp.current_sec + 1.0 / 30.0).min(dur));
                }
                if secondary_button(
                    ui,
                    "ce_restart",
                    Some(Icon::Replay),
                    "Restart",
                    p.muted,
                    false,
                    34.0,
                    p,
                    "Jump to 00:00",
                )
                .clicked()
                {
                    vp.seek(0.0);
                    vp.playing = true;
                }
                if secondary_button(
                    ui,
                    "ce_mute",
                    Some(Icon::Volume),
                    if vp.muted { "Unmute" } else { "Mute" },
                    p.warning,
                    vp.muted,
                    34.0,
                    p,
                    "Mute / Unmute playback audio",
                )
                .clicked()
                {
                    vp.toggle_mute();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{}  /  {}",
                            format_duration(vp.current_sec),
                            format_duration(dur)
                        ))
                        .font(sora(13.0))
                        .color(p.text),
                    );
                });
            });

            ui.add_space(spacing::MD);

            // Interactive Visual Timeline with Trim Selection Bar & Bookmark Pins
            let (tl_rect, tl_resp) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), 40.0),
                Sense::click_and_drag(),
            );
            let painter = ui.painter();
            painter.rect_filled(tl_rect, CornerRadius::same(spacing::RADIUS_SM), p.recessed);
            painter.rect_stroke(
                tl_rect,
                CornerRadius::same(spacing::RADIUS_SM),
                Stroke::new(1.0, p.border),
                StrokeKind::Inside,
            );

            // Highlighted trim window [trim_start .. trim_end]
            let s_frac = (app.trim_start / dur) as f32;
            let e_frac = (app.trim_end / dur) as f32;
            let trim_rect = Rect::from_min_max(
                Pos2::new(
                    tl_rect.left() + tl_rect.width() * s_frac,
                    tl_rect.top() + 3.0,
                ),
                Pos2::new(
                    tl_rect.left() + tl_rect.width() * e_frac,
                    tl_rect.bottom() - 3.0,
                ),
            );
            painter.rect_filled(trim_rect, CornerRadius::same(4), with_alpha(p.primary, 52));
            painter.rect_stroke(
                trim_rect,
                CornerRadius::same(4),
                Stroke::new(1.5, p.primary),
                StrokeKind::Inside,
            );

            // Bookmark pins along the timeline
            for &m in &app.preview_markers {
                let mf = (m / dur).clamp(0.0, 1.0) as f32;
                let mx = tl_rect.left() + tl_rect.width() * mf;
                painter.line_segment(
                    [
                        Pos2::new(mx, tl_rect.top() + 4.0),
                        Pos2::new(mx, tl_rect.bottom() - 4.0),
                    ],
                    Stroke::new(2.0, p.warning),
                );
                painter.circle_filled(Pos2::new(mx, tl_rect.top() + 6.0), 3.5, p.warning);
            }

            // Playhead needle
            let pf = (vp.current_sec / dur).clamp(0.0, 1.0) as f32;
            let px = tl_rect.left() + tl_rect.width() * pf;
            painter.line_segment(
                [
                    Pos2::new(px, tl_rect.top()),
                    Pos2::new(px, tl_rect.bottom()),
                ],
                Stroke::new(2.0, p.accent),
            );
            painter.circle_filled(Pos2::new(px, tl_rect.top() + 3.0), 4.5, p.accent);

            if (tl_resp.clicked() || tl_resp.dragged())
                && let Some(pos) = tl_resp.interact_pointer_pos()
            {
                let frac = ((pos.x - tl_rect.left()) / tl_rect.width()).clamp(0.0, 1.0) as f64;
                vp.seek(frac * dur);
            }

            // Clickable bookmark chips
            if !app.preview_markers.is_empty() {
                ui.add_space(spacing::SM);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Highlight Pins:")
                            .size(12.0)
                            .strong()
                            .color(p.warning),
                    );
                    for &m in &app.preview_markers {
                        if ui
                            .small_button(
                                RichText::new(format!("★ {}", format_duration(m))).color(p.warning),
                            )
                            .clicked()
                        {
                            vp.seek(m.clamp(0.0, dur));
                        }
                    }
                });
            }

            ui.add_space(spacing::MD);
            ui.separator();
            ui.add_space(spacing::SM);

            // Trim Range & Export Actions
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(spacing::SM);
                ui.label(
                    RichText::new("Lossless Trim:")
                        .size(12.5)
                        .strong()
                        .color(p.text),
                );
                ui.add(
                    egui::DragValue::new(&mut app.trim_start)
                        .speed(0.1)
                        .range(0.0..=(app.trim_end - 0.2).max(0.0))
                        .prefix("In ")
                        .suffix("s"),
                );
                ui.add(
                    egui::DragValue::new(&mut app.trim_end)
                        .speed(0.1)
                        .range((app.trim_start + 0.2).min(dur)..=dur)
                        .prefix("Out ")
                        .suffix("s"),
                );
                if ui.button("Set In").clicked() {
                    app.trim_start = vp.current_sec.min((app.trim_end - 0.2).max(0.0));
                }
                if ui.button("Set Out").clicked() {
                    app.trim_end = vp.current_sec.max((app.trim_start + 0.2).min(dur));
                }
                if ui
                    .button("±10s")
                    .on_hover_text("Select 10 seconds before and after playhead")
                    .clicked()
                {
                    app.trim_start = (vp.current_sec - 10.0).max(0.0);
                    app.trim_end = (vp.current_sec + 10.0)
                        .min(dur)
                        .max((app.trim_start + 0.2).min(dur));
                }

                ui.add_space(spacing::SM);

                if primary_button(
                    ui,
                    "ce_save_trim",
                    Some(Icon::Scissors),
                    "Save Lossless Trim",
                    p.primary,
                    34.0,
                    p,
                    "Create a trimmed copy without re-encoding",
                )
                .clicked()
                {
                    trim_req = Some((clip.path.clone(), app.trim_start, app.trim_end));
                }

                if secondary_button(
                    ui,
                    "ce_discord",
                    Some(Icon::Copy),
                    if app.discord_export_running {
                        "Compressing..."
                    } else {
                        "Discord <10MB"
                    },
                    p.success,
                    false,
                    34.0,
                    p,
                    "Compress natively under 10 MB for Discord & copy to clipboard",
                )
                .clicked()
                    && !app.discord_export_running
                {
                    discord_req = Some(clip.path.clone());
                }

                if secondary_button(
                    ui,
                    "ce_copy",
                    Some(Icon::Copy),
                    "Copy File",
                    p.accent,
                    false,
                    34.0,
                    p,
                    "Copy MP4 to Windows clipboard (Ctrl+V)",
                )
                .clicked()
                {
                    copy_req = Some(clip.path.clone());
                }
            });
        });
    } else {
        panel_card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Screenshot preview")
                        .size(13.0)
                        .color(p.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if secondary_button(
                        ui,
                        "ce_copy_img",
                        Some(Icon::Copy),
                        "Copy Screenshot",
                        p.accent,
                        false,
                        32.0,
                        p,
                        "Copy PNG to clipboard",
                    )
                    .clicked()
                    {
                        copy_req = Some(clip.path.clone());
                    }
                });
            });
        });
    }

    if let Some((path, s, e)) = trim_req {
        match trim_mp4_lossless(&PathBuf::from(&path), s, e) {
            Ok(out) => {
                app.refresh_clips();
                app.push_toast(
                    "Clip trimmed (lossless)",
                    file_name_only(&out.to_string_lossy()),
                    p.success,
                );
            }
            Err(err) => app.push_toast("Trim failed", err.to_string(), p.recording),
        }
    }
    if let Some(cp) = copy_req {
        app.copy_clip_to_clipboard(&cp, p);
    }
    if let Some(dp) = discord_req {
        app.start_discord_export(dp, p);
    }
}

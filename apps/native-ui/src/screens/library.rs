//! Screen C: LIBRARY — Modern Gaming Media Library with Grid/List Views, Filters & Discord Export.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use egui::{Color32, CornerRadius, CursorIcon, RichText, Stroke, Ui, Vec2};
use pulse_capture_core::gallery::{self, ClipItem};

use crate::app::navigation::{LibraryDateFilter, LibraryMediaFilter, LibraryViewMode};
use crate::app::{
    PulseNativeApp, file_name_only, format_bytes, format_duration, open_with_explorer,
};
use crate::components::buttons::{icon_button, secondary_button, segmented_tabs};
use crate::components::cards::{elevated_card, empty_state, panel_card};
use crate::icons::Icon;
use crate::theme::{Palette, sora, spacing, with_alpha};

pub fn render(app: &mut PulseNativeApp, ui: &mut Ui, p: Palette) {
    let mut game_folders: Vec<String> = app
        .clips
        .iter()
        .filter_map(|c| c.game_folder.clone())
        .collect();
    game_folders.sort();
    game_folders.dedup();
    if let Some(ref sel) = app.gallery_game_filter
        && !game_folders.iter().any(|g| g == sel)
    {
        app.gallery_game_filter = None;
    }

    // Filter Toolbar
    panel_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(spacing::SM);
            ui.add(
                egui::TextEdit::singleline(&mut app.gallery_search)
                    .hint_text("Search clips or games...")
                    .desired_width(210.0),
            );

            let m_opts = [
                LibraryMediaFilter::All,
                LibraryMediaFilter::Video,
                LibraryMediaFilter::Screenshot,
            ];
            let m_sel = m_opts
                .iter()
                .position(|&m| m == app.gallery_filter)
                .unwrap_or(0);
            if let Some(ni) = segmented_tabs(
                ui,
                "lib_media_filter",
                &["All", "Videos", "Screenshots"],
                m_sel,
                p.primary,
                p,
            ) {
                app.gallery_filter = m_opts[ni];
            }

            if !game_folders.is_empty() {
                let sel_lbl = app.gallery_game_filter.as_deref().unwrap_or("All Games");
                egui::ComboBox::from_id_salt("lib_game_combo")
                    .width(135.0)
                    .selected_text(sel_lbl)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(app.gallery_game_filter.is_none(), "All Games")
                            .clicked()
                        {
                            app.gallery_game_filter = None;
                        }
                        for gf in &game_folders {
                            let active = app.gallery_game_filter.as_deref() == Some(gf.as_str());
                            if ui.selectable_label(active, gf).clicked() {
                                app.gallery_game_filter = Some(gf.clone());
                            }
                        }
                    });
            }

            egui::ComboBox::from_id_salt("lib_date_combo")
                .width(110.0)
                .selected_text(app.gallery_date_filter.label())
                .show_ui(ui, |ui| {
                    for df in LibraryDateFilter::ALL {
                        ui.selectable_value(&mut app.gallery_date_filter, df, df.label());
                    }
                });

            if secondary_button(
                ui,
                "lib_fav_only",
                Some(Icon::Star),
                "Favorites",
                p.warning,
                app.gallery_favorites_only,
                30.0,
                p,
                "Show only starred favorites",
            )
            .clicked()
            {
                app.gallery_favorites_only = !app.gallery_favorites_only;
            }

            if secondary_button(
                ui,
                "lib_bm_only",
                Some(Icon::Bookmark),
                "Bookmarked",
                p.accent,
                app.gallery_bookmarked_only,
                30.0,
                p,
                "Show only clips with highlight bookmarks",
            )
            .clicked()
            {
                app.gallery_bookmarked_only = !app.gallery_bookmarked_only;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(
                    ui,
                    "lib_list_view",
                    Icon::List,
                    p.primary,
                    app.gallery_view_mode == LibraryViewMode::List,
                    30.0,
                    p,
                    "List view",
                )
                .clicked()
                {
                    app.gallery_view_mode = LibraryViewMode::List;
                }
                if icon_button(
                    ui,
                    "lib_grid_view",
                    Icon::Grid,
                    p.primary,
                    app.gallery_view_mode == LibraryViewMode::Grid,
                    30.0,
                    p,
                    "Grid view",
                )
                .clicked()
                {
                    app.gallery_view_mode = LibraryViewMode::Grid;
                }
                if icon_button(
                    ui,
                    "lib_refresh",
                    Icon::Refresh,
                    p.accent,
                    false,
                    30.0,
                    p,
                    "Refresh library",
                )
                .clicked()
                {
                    app.refresh_clips();
                }
                if icon_button(
                    ui,
                    "lib_open_dir",
                    Icon::Folder,
                    p.warning,
                    false,
                    30.0,
                    p,
                    "Open output folder",
                )
                .clicked()
                {
                    let res = app.settings.ensure_output_dir();
                    app.open_folder_or_toast(res, p);
                }
            });
        });
    });

    if app.discord_export_running {
        ui.add_space(spacing::SM);
        elevated_card(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Compressing clip natively under 10 MB for Discord...")
                        .size(12.5)
                        .color(p.accent),
                );
            });
        });
    }

    ui.add_space(spacing::MD);

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let max_age = app.gallery_date_filter.max_age_ms();
    let needle = app.gallery_search.trim().to_ascii_lowercase();

    let filtered: Vec<ClipItem> = app
        .clips
        .iter()
        .filter(|c| match app.gallery_filter {
            LibraryMediaFilter::All => true,
            LibraryMediaFilter::Video => c.kind == "video",
            LibraryMediaFilter::Screenshot => c.kind == "screenshot",
        })
        .filter(|c| {
            app.gallery_game_filter
                .as_deref()
                .is_none_or(|gf| c.game_folder.as_deref() == Some(gf))
        })
        .filter(|c| max_age.is_none_or(|age| now_ms.saturating_sub(c.created_ms) <= age))
        .filter(|c| !app.gallery_favorites_only || app.is_clip_favorite(&c.path))
        .filter(|c| !app.gallery_bookmarked_only || c.marker_count > 0)
        .filter(|c| {
            needle.is_empty()
                || c.name.to_ascii_lowercase().contains(&needle)
                || c.game_folder
                    .as_deref()
                    .is_some_and(|g| g.to_ascii_lowercase().contains(&needle))
        })
        .cloned()
        .collect();

    if filtered.is_empty() {
        empty_state(
            ui,
            Icon::Gallery,
            "No clips match your filters",
            "Try clearing search or date filters, or record a new clip in Capture Studio.",
            p,
        );
        return;
    }

    for clip in &filtered {
        app.request_thumbnail(clip);
    }

    let mut open_editor: Option<ClipItem> = None;
    let mut toggle_fav: Option<String> = None;
    let mut copy_path: Option<String> = None;
    let mut discord_path: Option<String> = None;
    let mut delete_path: Option<String> = None;
    let mut commit_rename: Option<(String, String)> = None;

    match app.gallery_view_mode {
        LibraryViewMode::Grid => {
            let cols_count = if ui.available_width() >= 1020.0 {
                3
            } else if ui.available_width() >= 640.0 {
                2
            } else {
                1
            };
            for row in filtered.chunks(cols_count) {
                ui.columns(cols_count, |cols| {
                    for (i, clip) in row.iter().enumerate() {
                        panel_card(p).show(&mut cols[i], |ui| {
                            ui.set_width(ui.available_width());
                            let thumb_h = 148.0;
                            if let Some(tex) = app.thumbs.get(&clip.path) {
                                let resp = ui.add(
                                    egui::Image::new(tex)
                                        .fit_to_exact_size(Vec2::new(ui.available_width(), thumb_h))
                                        .corner_radius(8.0)
                                        .sense(egui::Sense::click()),
                                );
                                if resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    ui.painter().rect_filled(
                                        resp.rect,
                                        CornerRadius::same(8),
                                        Color32::from_black_alpha(70),
                                    );
                                    ui.painter().rect_stroke(
                                        resp.rect,
                                        CornerRadius::same(8),
                                        Stroke::new(1.5, p.primary),
                                        egui::StrokeKind::Inside,
                                    );
                                    ui.painter().circle_filled(
                                        resp.rect.center(),
                                        20.0,
                                        with_alpha(p.primary, 225),
                                    );
                                    ui.painter().text(
                                        resp.rect.center() + Vec2::new(1.5, 0.0),
                                        egui::Align2::CENTER_CENTER,
                                        "▶",
                                        egui::FontId::proportional(15.0),
                                        Color32::WHITE,
                                    );
                                }
                                if resp.clicked() {
                                    open_editor = Some(clip.clone());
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
                                    open_editor = Some(clip.clone());
                                }
                            }

                            ui.add_space(spacing::SM);
                            let is_fav = app.is_clip_favorite(&clip.path);
                            if app.renaming_path.as_deref() == Some(clip.path.as_str()) {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut app.rename_buf)
                                            .desired_width(140.0),
                                    );
                                    if ui.small_button("Save").clicked() {
                                        commit_rename =
                                            Some((clip.path.clone(), app.rename_buf.clone()));
                                    }
                                    if ui.small_button("Cancel").clicked() {
                                        app.renaming_path = None;
                                    }
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    if ui
                                        .small_button(if is_fav {
                                            RichText::new("★").color(p.warning)
                                        } else {
                                            RichText::new("☆").color(p.muted)
                                        })
                                        .on_hover_text("Toggle favorite")
                                        .clicked()
                                    {
                                        toggle_fav = Some(clip.path.clone());
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&clip.name)
                                                .size(13.0)
                                                .strong()
                                                .color(p.text),
                                        )
                                        .truncate(),
                                    );
                                });
                            }

                            let meta = clip_meta_line(clip);
                            ui.label(RichText::new(meta).size(11.5).color(p.muted));
                            ui.add_space(6.0);

                            render_clip_actions(
                                app,
                                ui,
                                clip,
                                p,
                                &mut open_editor,
                                &mut copy_path,
                                &mut discord_path,
                                &mut delete_path,
                            );
                        });
                    }
                });
                ui.add_space(spacing::SM);
            }
        }
        LibraryViewMode::List => {
            for clip in &filtered {
                panel_card(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let thumb_sz = Vec2::new(112.0, 64.0);
                        if let Some(tex) = app.thumbs.get(&clip.path) {
                            let resp = ui.add(
                                egui::Image::new(tex)
                                    .fit_to_exact_size(thumb_sz)
                                    .corner_radius(6.0)
                                    .sense(egui::Sense::click()),
                            );
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            if resp.clicked() {
                                open_editor = Some(clip.clone());
                            }
                        } else {
                            let btn = egui::Button::new(
                                RichText::new(if clip.kind == "video" { "VID" } else { "IMG" })
                                    .size(11.0)
                                    .color(p.muted),
                            )
                            .min_size(thumb_sz)
                            .fill(p.recessed)
                            .corner_radius(CornerRadius::same(6));
                            if ui.add(btn).clicked() {
                                open_editor = Some(clip.clone());
                            }
                        }

                        ui.add_space(spacing::SM);
                        ui.vertical(|ui| {
                            let is_fav = app.is_clip_favorite(&clip.path);
                            ui.horizontal(|ui| {
                                if ui
                                    .small_button(if is_fav {
                                        RichText::new("★").color(p.warning)
                                    } else {
                                        RichText::new("☆").color(p.muted)
                                    })
                                    .clicked()
                                {
                                    toggle_fav = Some(clip.path.clone());
                                }
                                ui.label(
                                    RichText::new(&clip.name).size(13.5).strong().color(p.text),
                                );
                            });
                            ui.label(
                                RichText::new(clip_meta_line(clip))
                                    .size(11.5)
                                    .color(p.muted),
                            );
                            ui.add_space(4.0);
                            render_clip_actions(
                                app,
                                ui,
                                clip,
                                p,
                                &mut open_editor,
                                &mut copy_path,
                                &mut discord_path,
                                &mut delete_path,
                            );
                        });
                    });
                });
                ui.add_space(spacing::SM);
            }
        }
    }

    if let Some(c) = open_editor {
        app.open_in_clip_editor(c);
    }
    if let Some(fp) = toggle_fav {
        app.toggle_clip_favorite(&fp, p);
    }
    if let Some(cp) = copy_path {
        app.copy_clip_to_clipboard(&cp, p);
    }
    if let Some(dp) = discord_path {
        app.start_discord_export(dp, p);
    }
    if let Some((old_p, new_stem)) = commit_rename {
        match gallery::rename_clip(&PathBuf::from(&old_p), &new_stem) {
            Ok(new_path) => {
                if let Some(pos) = app
                    .settings
                    .favorite_clips
                    .iter()
                    .position(|f| f.eq_ignore_ascii_case(&old_p))
                {
                    app.settings.favorite_clips[pos] = new_path.to_string_lossy().into_owned();
                    app.save_settings();
                }
                app.renaming_path = None;
                app.refresh_clips();
                app.push_toast("Clip renamed", new_stem, p.success);
            }
            Err(e) => app.push_toast("Rename failed", e.to_string(), p.recording),
        }
    }
    if let Some(del_p) = delete_path {
        if app.preview_clip.as_ref().is_some_and(|c| c.path == del_p) {
            app.close_preview();
        }
        match gallery::delete_clip(&PathBuf::from(&del_p)) {
            Ok(()) => {
                app.thumbs.remove(&del_p);
                app.settings
                    .favorite_clips
                    .retain(|f| !f.eq_ignore_ascii_case(&del_p));
                app.save_settings();
                app.refresh_clips();
                app.push_toast("Clip deleted", file_name_only(&del_p), p.accent);
            }
            Err(e) => app.push_toast("Delete failed", e.to_string(), p.recording),
        }
    }
}

fn clip_meta_line(clip: &ClipItem) -> String {
    format!(
        "{}{}{}{}{}",
        clip.game_folder
            .as_deref()
            .map(|g| format!("{g} · "))
            .unwrap_or_default(),
        format_bytes(clip.size_bytes),
        clip.duration_sec
            .map(|d| format!(" · {}", format_duration(d)))
            .unwrap_or_default(),
        clip.width
            .zip(clip.height)
            .map(|(w, h)| format!(" · {w}×{h}"))
            .unwrap_or_default(),
        if clip.marker_count > 0 {
            format!(" · {} pins", clip.marker_count)
        } else {
            String::new()
        }
    )
}

#[allow(clippy::too_many_arguments)]
fn render_clip_actions(
    app: &mut PulseNativeApp,
    ui: &mut Ui,
    clip: &ClipItem,
    p: Palette,
    open_editor: &mut Option<ClipItem>,
    copy_path: &mut Option<String>,
    discord_path: &mut Option<String>,
    delete_path: &mut Option<String>,
) {
    ui.horizontal_wrapped(|ui| {
        if ui
            .small_button(RichText::new("Edit / Play").color(p.primary))
            .clicked()
        {
            *open_editor = Some(clip.clone());
        }
        if ui
            .small_button("Copy")
            .on_hover_text("Copy file to clipboard (Ctrl+V in Discord)")
            .clicked()
        {
            *copy_path = Some(clip.path.clone());
        }
        if clip.kind == "video"
            && ui
                .add_enabled(
                    !app.discord_export_running,
                    egui::Button::new(RichText::new("<10MB").color(p.success)).small(),
                )
                .on_hover_text("Compress under 10 MB for Discord & auto-copy")
                .clicked()
        {
            *discord_path = Some(clip.path.clone());
        }
        if ui
            .small_button("Open")
            .on_hover_text("Open in OS player")
            .clicked()
        {
            open_with_explorer(&clip.path);
        }
        let confirming = app.confirm_delete_path.as_deref() == Some(clip.path.as_str());
        if confirming {
            if ui
                .small_button(RichText::new("Confirm?").strong().color(p.recording))
                .clicked()
            {
                *delete_path = Some(clip.path.clone());
                app.confirm_delete_path = None;
            }
            if ui.small_button("Cancel").clicked() {
                app.confirm_delete_path = None;
            }
        } else {
            if ui.small_button("Rename").clicked() {
                app.confirm_delete_path = None;
                app.renaming_path = Some(clip.path.clone());
                app.rename_buf = clip
                    .name
                    .rsplit_once('.')
                    .map(|(s, _)| s.to_string())
                    .unwrap_or_else(|| clip.name.clone());
            }
            if ui
                .small_button(RichText::new("Delete").color(p.recording))
                .clicked()
            {
                app.confirm_delete_path = Some(clip.path.clone());
            }
        }
    });
}

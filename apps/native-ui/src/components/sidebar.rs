//! Collapsible Pulse Capture navigation sidebar with main 7 routes, Settings, hardware status,
//! and application version.

use egui::{
    Color32, CornerRadius, CursorIcon, Frame, Margin, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, TextureHandle, Ui, Vec2,
};
use pulse_capture_core::telemetry::GpuStatus;

use crate::app::navigation::NavRoute;
use crate::components::buttons::icon_button;
use crate::icons::{Icon, paint_icon};
use crate::theme::gradients::{GRAD_BRAND_VIOLET, GRAD_PREMIUM_VIOLET, paint_rounded_gradient};
use crate::theme::{Palette, lerp_color, sora, spacing, with_alpha};

pub struct SidebarAction {
    pub navigate_to: Option<NavRoute>,
    pub toggle_collapse: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn render_sidebar(
    ui: &mut Ui,
    current: NavRoute,
    collapsed: bool,
    clip_count: usize,
    logo_tex: Option<&TextureHandle>,
    gpu: &GpuStatus,
    p: Palette,
) -> SidebarAction {
    let mut action = SidebarAction {
        navigate_to: None,
        toggle_collapse: false,
    };

    let width = if collapsed {
        spacing::SIDEBAR_COLLAPSED_W
    } else {
        spacing::SIDEBAR_EXPANDED_W
    };

    egui::Panel::left("pulse_sidebar")
        .exact_size(width)
        .frame(
            Frame::new()
                .fill(p.sidebar)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::symmetric(if collapsed { 10 } else { 14 }, 14)),
        )
        .show(ui, |ui| {
            // Brand Header + Collapse Toggle
            ui.horizontal(|ui| {
                if let Some(tex) = logo_tex {
                    ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::splat(30.0)));
                }
                if !collapsed {
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            ui.label(RichText::new("PULSE").font(sora(14.5)).color(p.text));
                            ui.label(RichText::new("CAPTURE").font(sora(14.5)).color(p.primary));
                        });
                        ui.label(
                            RichText::new("GAME RECORDER")
                                .size(9.0)
                                .strong()
                                .color(p.muted),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(
                            ui,
                            "sidebar_collapse",
                            Icon::Sidebar,
                            p.primary,
                            false,
                            28.0,
                            p,
                            "Collapse sidebar",
                        )
                        .clicked()
                        {
                            action.toggle_collapse = true;
                        }
                    });
                }
            });

            if collapsed {
                ui.add_space(spacing::SM);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    if icon_button(
                        ui,
                        "sidebar_expand",
                        Icon::Sidebar,
                        p.primary,
                        false,
                        30.0,
                        p,
                        "Expand sidebar",
                    )
                    .clicked()
                    {
                        action.toggle_collapse = true;
                    }
                });
            }

            ui.add_space(spacing::MD);

            let groups: &[(&str, &[NavRoute])] = &[
                ("MAIN", &[NavRoute::Overview, NavRoute::CaptureStudio]),
                (
                    "MEDIA",
                    &[
                        NavRoute::Library,
                        NavRoute::ClipEditor,
                        NavRoute::AudioMixer,
                    ],
                ),
                ("SYSTEM", &[NavRoute::GameProfiles, NavRoute::Overlay]),
            ];

            for (gi, (group_title, routes)) in groups.iter().enumerate() {
                if gi > 0 {
                    ui.add_space(spacing::SM);
                }
                if !collapsed {
                    ui.label(
                        RichText::new(*group_title)
                            .size(9.5)
                            .strong()
                            .color(with_alpha(p.muted, 185)),
                    );
                    ui.add_space(4.0);
                }
                for &route in *routes {
                    let badge = if route == NavRoute::Library && clip_count > 0 {
                        Some(clip_count.to_string())
                    } else {
                        None
                    };
                    if nav_row(ui, route, current == route, collapsed, badge.as_deref(), p) {
                        action.navigate_to = Some(route);
                    }
                    ui.add_space(3.0);
                }
            }

            // Bottom Section: Settings + Hardware Status + App Version
            ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                if !collapsed {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .size(10.5)
                                .color(p.muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(if cfg!(windows) { "Windows" } else { "Linux" })
                                    .size(10.5)
                                    .color(p.muted),
                            );
                        });
                    });
                    ui.add_space(spacing::SM);

                    // Hardware status compact card
                    Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(spacing::RADIUS_MD))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let dot_col = if gpu.nvenc_available {
                                    p.success
                                } else {
                                    p.accent
                                };
                                let (dr, _) =
                                    ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                                ui.painter().circle_filled(dr.center(), 3.8, dot_col);
                                ui.label(
                                    RichText::new(if gpu.nvenc_available {
                                        "NVENC Ready"
                                    } else {
                                        "Hardware Ready"
                                    })
                                    .size(11.0)
                                    .strong()
                                    .color(dot_col),
                                );
                            });
                            ui.add_space(3.0);
                            ui.add(
                                egui::Label::new(RichText::new(&gpu.name).size(11.5).color(p.text))
                                    .truncate(),
                            );
                        });
                    ui.add_space(spacing::SM);
                }

                if nav_row(
                    ui,
                    NavRoute::Settings,
                    current == NavRoute::Settings,
                    collapsed,
                    None,
                    p,
                ) {
                    action.navigate_to = Some(NavRoute::Settings);
                }
                ui.add_space(spacing::XS);
                ui.separator();
            });
        });

    action
}

fn nav_row(
    ui: &mut Ui,
    route: NavRoute,
    active: bool,
    collapsed: bool,
    badge: Option<&str>,
    p: Palette,
) -> bool {
    let row_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 36.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let hov = ui.ctx().animate_bool_with_time(
        egui::Id::unique(("snav_h", route.label())),
        resp.hovered(),
        0.13,
    );

    let painter = ui.painter();
    if active && p.is_dark {
        paint_rounded_gradient(
            painter,
            rect,
            spacing::RADIUS_BTN as f32,
            GRAD_PREMIUM_VIOLET.adjusted(-0.22),
        );
    } else {
        let fill = if active {
            lerp_color(p.surface, p.primary, 0.16)
        } else if hov > 0.01 {
            with_alpha(p.surface_hover, (hov * 225.0) as u8)
        } else {
            Color32::TRANSPARENT
        };
        painter.rect_filled(rect, CornerRadius::same(spacing::RADIUS_BTN), fill);
    }

    if active {
        painter.rect_stroke(
            rect,
            CornerRadius::same(spacing::RADIUS_BTN),
            Stroke::new(1.0, with_alpha(p.primary, 130)),
            StrokeKind::Inside,
        );
        let bar = Rect::from_min_max(
            Pos2::new(rect.left() + 2.0, rect.top() + 7.0),
            Pos2::new(rect.left() + 5.0, rect.bottom() - 7.0),
        );
        paint_rounded_gradient(painter, bar, 2.0, GRAD_BRAND_VIOLET);
    }

    let icon_x = if collapsed {
        rect.center().x
    } else {
        rect.left() + 20.0
    };
    let ir = Rect::from_center_size(Pos2::new(icon_x, rect.center().y), Vec2::splat(15.5));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ir));
    let ic = if active {
        p.primary
    } else {
        lerp_color(p.muted, p.text, hov * 0.8)
    };
    paint_icon(&mut child, route.icon(), 15.5, ic);

    if !collapsed {
        let painter = ui.painter();
        painter.text(
            Pos2::new(rect.left() + 38.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            route.label(),
            egui::FontId::proportional(13.0),
            if active {
                p.text
            } else {
                lerp_color(p.muted, p.text, hov * 0.85)
            },
        );
        if let Some(b) = badge {
            let g = painter.layout_no_wrap(b.to_owned(), egui::FontId::proportional(10.5), p.muted);
            let pill = Rect::from_center_size(
                Pos2::new(rect.right() - 18.0, rect.center().y),
                Vec2::new((g.size().x + 12.0).max(22.0), 18.0),
            );
            painter.rect_filled(pill, CornerRadius::same(9), p.elevated);
            painter.text(
                pill.center(),
                egui::Align2::CENTER_CENTER,
                b,
                egui::FontId::proportional(10.5),
                p.muted,
            );
        }
    }

    let resp = if collapsed {
        resp.on_hover_text(route.label())
    } else {
        resp
    };
    resp.clicked()
}

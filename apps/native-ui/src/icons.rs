//! Crisp Lucide-style GPU vector icons painted directly with `egui::Painter`.

use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Home,
    Gallery,
    Settings,
    Overlay,
    Camera,
    Sun,
    Moon,
    Folder,
    Play,
    Pause,
    Stop,
    Replay,
    Refresh,
    Monitor,
    Window,
    Fullscreen,
    Trash,
    Edit,
    Close,
    Capture,
    Scissors,
    Sliders,
    Gamepad,
    Star,
    Copy,
    Bookmark,
    Grid,
    List,
    Sidebar,
    Volume,
    Mic,
    Cpu,
    Check,
}

/// Paints a crisp 16×16 (or `size×size`) stroke icon aligned with text.
pub fn paint_icon(ui: &mut Ui, icon: Icon, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    let s = Stroke::new((size * 0.11).clamp(1.3, 2.0), color);
    let c = rect.center();
    let r = size * 0.36;

    match icon {
        Icon::Home => {
            let top = Pos2::new(c.x, c.y - r);
            let left = Pos2::new(c.x - r, c.y - r * 0.1);
            let right = Pos2::new(c.x + r, c.y - r * 0.1);
            p.line_segment([left, top], s);
            p.line_segment([top, right], s);
            let body = Rect::from_min_max(
                Pos2::new(c.x - r * 0.72, c.y - r * 0.05),
                Pos2::new(c.x + r * 0.72, c.y + r * 0.92),
            );
            p.rect_stroke(body, CornerRadius::same(2), s, StrokeKind::Middle);
        }
        Icon::Gallery => {
            let box_r = Rect::from_center_size(c, Vec2::new(r * 2.0, r * 1.55));
            p.rect_stroke(box_r, CornerRadius::same(3), s, StrokeKind::Middle);
            let tri = vec![
                Pos2::new(c.x - r * 0.25, c.y - r * 0.35),
                Pos2::new(c.x + r * 0.4, c.y),
                Pos2::new(c.x - r * 0.25, c.y + r * 0.35),
            ];
            p.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        Icon::Settings => {
            p.circle_stroke(c, r * 0.72, s);
            p.circle_filled(c, r * 0.24, color);
            for i in 0..4 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_2;
                let d = Vec2::new(a.cos(), a.sin());
                p.line_segment([c + d * (r * 0.72), c + d * (r * 1.05)], s);
            }
        }
        Icon::Overlay => {
            let back = Rect::from_min_max(
                Pos2::new(c.x - r * 0.9, c.y - r * 0.8),
                Pos2::new(c.x + r * 0.45, c.y + r * 0.35),
            );
            let front = Rect::from_min_max(
                Pos2::new(c.x - r * 0.35, c.y - r * 0.2),
                Pos2::new(c.x + r * 0.95, c.y + r * 0.85),
            );
            p.rect_stroke(back, CornerRadius::same(2), s, StrokeKind::Middle);
            p.rect_stroke(front, CornerRadius::same(2), s, StrokeKind::Middle);
        }
        Icon::Camera => {
            let body =
                Rect::from_center_size(Pos2::new(c.x, c.y + r * 0.1), Vec2::new(r * 2.0, r * 1.35));
            p.rect_stroke(body, CornerRadius::same(3), s, StrokeKind::Middle);
            p.circle_stroke(Pos2::new(c.x, c.y + r * 0.1), r * 0.36, s);
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.35, c.y - r * 0.65),
                    Pos2::new(c.x + r * 0.35, c.y - r * 0.65),
                ],
                s,
            );
        }
        Icon::Sun => {
            p.circle_stroke(c, r * 0.48, s);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let d = Vec2::new(a.cos(), a.sin());
                p.line_segment([c + d * (r * 0.72), c + d * (r * 1.02)], s);
            }
        }
        Icon::Moon => {
            p.circle_stroke(c, r * 0.72, s);
            p.circle_filled(
                Pos2::new(c.x + r * 0.35, c.y - r * 0.25),
                r * 0.48,
                Color32::from_rgb(0x14, 0x18, 0x26),
            );
        }
        Icon::Folder => {
            let body = Rect::from_min_max(
                Pos2::new(c.x - r, c.y - r * 0.45),
                Pos2::new(c.x + r, c.y + r * 0.78),
            );
            p.rect_stroke(body, CornerRadius::same(2), s, StrokeKind::Middle);
            p.line_segment(
                [
                    Pos2::new(c.x - r, c.y - r * 0.72),
                    Pos2::new(c.x - r * 0.15, c.y - r * 0.72),
                ],
                s,
            );
        }
        Icon::Play => {
            let tri = vec![
                Pos2::new(c.x - r * 0.45, c.y - r * 0.65),
                Pos2::new(c.x + r * 0.75, c.y),
                Pos2::new(c.x - r * 0.45, c.y + r * 0.65),
            ];
            p.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        Icon::Pause => {
            let w = r * 0.38;
            let h = r * 1.3;
            p.rect_filled(
                Rect::from_center_size(Pos2::new(c.x - r * 0.4, c.y), Vec2::new(w, h)),
                CornerRadius::same(1),
                color,
            );
            p.rect_filled(
                Rect::from_center_size(Pos2::new(c.x + r * 0.4, c.y), Vec2::new(w, h)),
                CornerRadius::same(1),
                color,
            );
        }
        Icon::Stop => {
            p.rect_filled(
                Rect::from_center_size(c, Vec2::splat(r * 1.25)),
                CornerRadius::same(2),
                color,
            );
        }
        Icon::Replay => {
            p.circle_stroke(c, r * 0.72, s);
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.95, c.y - r * 0.3),
                    Pos2::new(c.x - r * 0.5, c.y - r * 0.3),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.95, c.y - r * 0.3),
                    Pos2::new(c.x - r * 0.95, c.y - r * 0.75),
                ],
                s,
            );
        }
        Icon::Refresh => {
            p.circle_stroke(c, r * 0.68, s);
            p.circle_filled(Pos2::new(c.x + r * 0.68, c.y), r * 0.22, color);
        }
        Icon::Monitor => {
            let scr = Rect::from_min_max(
                Pos2::new(c.x - r, c.y - r * 0.8),
                Pos2::new(c.x + r, c.y + r * 0.45),
            );
            p.rect_stroke(scr, CornerRadius::same(2), s, StrokeKind::Middle);
            p.line_segment(
                [
                    Pos2::new(c.x, c.y + r * 0.45),
                    Pos2::new(c.x, c.y + r * 0.88),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.45, c.y + r * 0.88),
                    Pos2::new(c.x + r * 0.45, c.y + r * 0.88),
                ],
                s,
            );
        }
        Icon::Window => {
            let w = Rect::from_center_size(c, Vec2::new(r * 1.9, r * 1.5));
            p.rect_stroke(w, CornerRadius::same(2), s, StrokeKind::Middle);
            p.line_segment(
                [
                    Pos2::new(w.left(), w.top() + r * 0.42),
                    Pos2::new(w.right(), w.top() + r * 0.42),
                ],
                s,
            );
        }
        Icon::Fullscreen => {
            let arm = r * 0.55;
            p.line_segment(
                [
                    Pos2::new(c.x - r, c.y - r),
                    Pos2::new(c.x - r + arm, c.y - r),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - r, c.y - r),
                    Pos2::new(c.x - r, c.y - r + arm),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + r, c.y - r),
                    Pos2::new(c.x + r - arm, c.y - r),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + r, c.y - r),
                    Pos2::new(c.x + r, c.y - r + arm),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - r, c.y + r),
                    Pos2::new(c.x - r + arm, c.y + r),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - r, c.y + r),
                    Pos2::new(c.x - r, c.y + r - arm),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + r, c.y + r),
                    Pos2::new(c.x + r - arm, c.y + r),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + r, c.y + r),
                    Pos2::new(c.x + r, c.y + r - arm),
                ],
                s,
            );
        }
        Icon::Trash => {
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.85, c.y - r * 0.55),
                    Pos2::new(c.x + r * 0.85, c.y - r * 0.55),
                ],
                s,
            );
            let bin = Rect::from_min_max(
                Pos2::new(c.x - r * 0.62, c.y - r * 0.55),
                Pos2::new(c.x + r * 0.62, c.y + r * 0.85),
            );
            p.rect_stroke(bin, CornerRadius::same(2), s, StrokeKind::Middle);
        }
        Icon::Edit => {
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.7, c.y + r * 0.7),
                    Pos2::new(c.x + r * 0.7, c.y - r * 0.7),
                ],
                s,
            );
        }
        Icon::Close => {
            let d = r * 0.65;
            p.line_segment(
                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                s,
            );
            p.line_segment(
                [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                s,
            );
        }
        Icon::Capture => {
            p.circle_stroke(c, r * 0.85, s);
            p.circle_filled(c, r * 0.42, color);
        }
        Icon::Scissors => {
            p.circle_stroke(Pos2::new(c.x - r * 0.48, c.y + r * 0.48), r * 0.28, s);
            p.circle_stroke(Pos2::new(c.x - r * 0.48, c.y - r * 0.48), r * 0.28, s);
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.25, c.y + r * 0.30),
                    Pos2::new(c.x + r * 0.82, c.y - r * 0.62),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.25, c.y - r * 0.30),
                    Pos2::new(c.x + r * 0.82, c.y + r * 0.62),
                ],
                s,
            );
        }
        Icon::Sliders => {
            for (i, knob_y) in [(-0.55f32, -0.15f32), (0.0, 0.35), (0.55, -0.35)].into_iter() {
                let x = c.x + i * r;
                p.line_segment(
                    [Pos2::new(x, c.y - r * 0.85), Pos2::new(x, c.y + r * 0.85)],
                    s,
                );
                p.circle_filled(Pos2::new(x, c.y + knob_y * r), r * 0.22, color);
            }
        }
        Icon::Gamepad => {
            let body = Rect::from_center_size(c, Vec2::new(r * 2.1, r * 1.25));
            p.rect_stroke(body, CornerRadius::same(5), s, StrokeKind::Middle);
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.55, c.y),
                    Pos2::new(c.x - r * 0.15, c.y),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.35, c.y - r * 0.2),
                    Pos2::new(c.x - r * 0.35, c.y + r * 0.2),
                ],
                s,
            );
            p.circle_filled(Pos2::new(c.x + r * 0.32, c.y - r * 0.12), r * 0.14, color);
            p.circle_filled(Pos2::new(c.x + r * 0.58, c.y + r * 0.12), r * 0.14, color);
        }
        Icon::Star => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let angle = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
                let rad = if i % 2 == 0 { r * 0.95 } else { r * 0.42 };
                pts.push(Pos2::new(c.x + angle.cos() * rad, c.y + angle.sin() * rad));
            }
            p.add(egui::Shape::closed_line(pts, s));
        }
        Icon::Copy => {
            let back = Rect::from_min_max(
                Pos2::new(c.x - r * 0.85, c.y - r * 0.85),
                Pos2::new(c.x + r * 0.25, c.y + r * 0.25),
            );
            let front = Rect::from_min_max(
                Pos2::new(c.x - r * 0.25, c.y - r * 0.25),
                Pos2::new(c.x + r * 0.85, c.y + r * 0.85),
            );
            p.rect_stroke(back, CornerRadius::same(2), s, StrokeKind::Middle);
            p.rect_stroke(front, CornerRadius::same(2), s, StrokeKind::Middle);
        }
        Icon::Bookmark => {
            let pts = vec![
                Pos2::new(c.x - r * 0.55, c.y - r * 0.85),
                Pos2::new(c.x + r * 0.55, c.y - r * 0.85),
                Pos2::new(c.x + r * 0.55, c.y + r * 0.85),
                Pos2::new(c.x, c.y + r * 0.35),
                Pos2::new(c.x - r * 0.55, c.y + r * 0.85),
            ];
            p.add(egui::Shape::closed_line(pts, s));
        }
        Icon::Grid => {
            for (dx, dy) in [(-0.48, -0.48), (0.48, -0.48), (-0.48, 0.48), (0.48, 0.48)] {
                let cell = Rect::from_center_size(
                    Pos2::new(c.x + dx * r, c.y + dy * r),
                    Vec2::splat(r * 0.65),
                );
                p.rect_stroke(cell, CornerRadius::same(2), s, StrokeKind::Middle);
            }
        }
        Icon::List => {
            for dy in [-0.55f32, 0.0, 0.55] {
                let y = c.y + dy * r;
                p.circle_filled(Pos2::new(c.x - r * 0.72, y), r * 0.14, color);
                p.line_segment(
                    [Pos2::new(c.x - r * 0.35, y), Pos2::new(c.x + r * 0.85, y)],
                    s,
                );
            }
        }
        Icon::Sidebar => {
            let box_r = Rect::from_center_size(c, Vec2::new(r * 1.9, r * 1.65));
            p.rect_stroke(box_r, CornerRadius::same(2), s, StrokeKind::Middle);
            let div_x = box_r.left() + box_r.width() * 0.34;
            p.line_segment(
                [
                    Pos2::new(div_x, box_r.top()),
                    Pos2::new(div_x, box_r.bottom()),
                ],
                s,
            );
        }
        Icon::Volume => {
            let cone = vec![
                Pos2::new(c.x - r * 0.85, c.y - r * 0.28),
                Pos2::new(c.x - r * 0.38, c.y - r * 0.28),
                Pos2::new(c.x + r * 0.05, c.y - r * 0.72),
                Pos2::new(c.x + r * 0.05, c.y + r * 0.72),
                Pos2::new(c.x - r * 0.38, c.y + r * 0.28),
                Pos2::new(c.x - r * 0.85, c.y + r * 0.28),
            ];
            p.add(egui::Shape::closed_line(cone, s));
            p.line_segment(
                [
                    Pos2::new(c.x + r * 0.42, c.y - r * 0.32),
                    Pos2::new(c.x + r * 0.42, c.y + r * 0.32),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x + r * 0.75, c.y - r * 0.55),
                    Pos2::new(c.x + r * 0.75, c.y + r * 0.55),
                ],
                s,
            );
        }
        Icon::Mic => {
            let cap = Rect::from_center_size(
                Pos2::new(c.x, c.y - r * 0.22),
                Vec2::new(r * 0.76, r * 1.15),
            );
            p.rect_stroke(cap, CornerRadius::same(4), s, StrokeKind::Middle);
            p.line_segment(
                [
                    Pos2::new(c.x, c.y + r * 0.38),
                    Pos2::new(c.x, c.y + r * 0.88),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.42, c.y + r * 0.88),
                    Pos2::new(c.x + r * 0.42, c.y + r * 0.88),
                ],
                s,
            );
        }
        Icon::Cpu => {
            let core = Rect::from_center_size(c, Vec2::splat(r * 1.25));
            p.rect_stroke(core, CornerRadius::same(2), s, StrokeKind::Middle);
            p.rect_filled(
                Rect::from_center_size(c, Vec2::splat(r * 0.45)),
                CornerRadius::same(1),
                color,
            );
            for off in [-0.32f32, 0.32] {
                p.line_segment(
                    [
                        Pos2::new(c.x + off * r, core.top()),
                        Pos2::new(c.x + off * r, core.top() - r * 0.35),
                    ],
                    s,
                );
                p.line_segment(
                    [
                        Pos2::new(c.x + off * r, core.bottom()),
                        Pos2::new(c.x + off * r, core.bottom() + r * 0.35),
                    ],
                    s,
                );
                p.line_segment(
                    [
                        Pos2::new(core.left(), c.y + off * r),
                        Pos2::new(core.left() - r * 0.35, c.y + off * r),
                    ],
                    s,
                );
                p.line_segment(
                    [
                        Pos2::new(core.right(), c.y + off * r),
                        Pos2::new(core.right() + r * 0.35, c.y + off * r),
                    ],
                    s,
                );
            }
        }
        Icon::Check => {
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.72, c.y + r * 0.05),
                    Pos2::new(c.x - r * 0.18, c.y + r * 0.58),
                ],
                s,
            );
            p.line_segment(
                [
                    Pos2::new(c.x - r * 0.18, c.y + r * 0.58),
                    Pos2::new(c.x + r * 0.78, c.y - r * 0.52),
                ],
                s,
            );
        }
    }
}

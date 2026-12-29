//! Native GPU-accelerated `egui::Mesh` gradient painting helpers for MIDNIGHT PULSE.
//! Zero external textures, zero WebView/CSS, minimal vertex counts, smooth rounded corners.

#![allow(dead_code)]

use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, epaint::Vertex};

use crate::theme::colors::{lerp_color, with_alpha};

/// A 2- or 3-stop angled linear gradient specification.
#[derive(Clone, Copy)]
pub struct GradientSpec {
    pub angle_deg: f32,
    pub start: Color32,
    pub mid: Option<(f32, Color32)>,
    pub end: Color32,
}

impl GradientSpec {
    pub const fn two(angle_deg: f32, start: Color32, end: Color32) -> Self {
        Self {
            angle_deg,
            start,
            mid: None,
            end,
        }
    }

    pub const fn three(
        angle_deg: f32,
        start: Color32,
        mid_t: f32,
        mid: Color32,
        end: Color32,
    ) -> Self {
        Self {
            angle_deg,
            start,
            mid: Some((mid_t, mid)),
            end,
        }
    }

    /// Evaluates the gradient color at normalized position `t` in `[0.0, 1.0]`.
    #[inline]
    pub fn sample(&self, t: f32) -> Color32 {
        let t = t.clamp(0.0, 1.0);
        if let Some((mt, mc)) = self.mid {
            if t <= mt {
                lerp_color(self.start, mc, if mt > 0.0 { t / mt } else { 0.0 })
            } else {
                let denom = (1.0 - mt).max(0.0001);
                lerp_color(mc, self.end, (t - mt) / denom)
            }
        } else {
            lerp_color(self.start, self.end, t)
        }
    }

    /// Evaluates the gradient color at screen coordinate `pos` inside `rect`.
    #[inline]
    pub fn sample_at(&self, rect: Rect, pos: Pos2) -> Color32 {
        let w = rect.width().max(1.0);
        let h = rect.height().max(1.0);
        let nx = (pos.x - rect.left()) / w - 0.5;
        let ny = (pos.y - rect.top()) / h - 0.5;
        // CSS linear-gradient angle convention: 0deg = bottom->top, 90deg = left->right, 135deg = TL->BR
        let rad = (self.angle_deg - 90.0).to_radians();
        let dx = rad.cos();
        let dy = rad.sin();
        let proj = nx * dx + ny * dy;
        let extent = (dx.abs() + dy.abs()).max(0.5) * 0.5;
        let t = (proj / (extent * 2.0) + 0.5).clamp(0.0, 1.0);
        self.sample(t)
    }

    /// Returns a subtle brightness-adjusted copy for hover/press states.
    #[inline]
    pub fn adjusted(&self, lift: f32) -> Self {
        let adjust = |c: Color32| {
            if lift >= 0.0 {
                lerp_color(c, Color32::WHITE, lift.min(0.35))
            } else {
                lerp_color(c, Color32::BLACK, (-lift).min(0.35))
            }
        };
        Self {
            angle_deg: self.angle_deg,
            start: adjust(self.start),
            mid: self.mid.map(|(t, c)| (t, adjust(c))),
            end: adjust(self.end),
        }
    }
}

// ============================================================================
// Official MIDNIGHT PULSE Gradients
// ============================================================================

/// Primary brand gradient: 135deg, #7665E8 -> #8B78FF -> #B09AFF
pub const GRAD_BRAND_VIOLET: GradientSpec = GradientSpec::three(
    135.0,
    Color32::from_rgb(0x76, 0x65, 0xE8),
    0.50,
    Color32::from_rgb(0x8B, 0x78, 0xFF),
    Color32::from_rgb(0xB0, 0x9A, 0xFF),
);

/// Cyber cyan gradient: 135deg, #087FAD -> #22C7DF -> #65E8F3
pub const GRAD_CYBER_CYAN: GradientSpec = GradientSpec::three(
    135.0,
    Color32::from_rgb(0x08, 0x7F, 0xAD),
    0.55,
    Color32::from_rgb(0x22, 0xC7, 0xDF),
    Color32::from_rgb(0x65, 0xE8, 0xF3),
);

/// Recording gradient: 135deg, #D92E50 -> #FF4F70 -> #FF8498
pub const GRAD_RECORDING_RED: GradientSpec = GradientSpec::three(
    135.0,
    Color32::from_rgb(0xD9, 0x2E, 0x50),
    0.55,
    Color32::from_rgb(0xFF, 0x4F, 0x70),
    Color32::from_rgb(0xFF, 0x84, 0x98),
);

/// Gaming aurora gradient: 120deg, #171D36 -> #34345D -> #493D77
pub const GRAD_GAMING_AURORA: GradientSpec = GradientSpec::three(
    120.0,
    Color32::from_rgb(0x17, 0x1D, 0x36),
    0.48,
    Color32::from_rgb(0x34, 0x34, 0x5D),
    Color32::from_rgb(0x49, 0x3D, 0x77),
);

/// Success gradient: 135deg, #168B68 -> #35CF8B -> #75EDB8
pub const GRAD_SUCCESS_GREEN: GradientSpec = GradientSpec::three(
    135.0,
    Color32::from_rgb(0x16, 0x8B, 0x68),
    0.55,
    Color32::from_rgb(0x35, 0xCF, 0x8B),
    Color32::from_rgb(0x75, 0xED, 0xB8),
);

/// Premium gradient: 135deg, #382B69 -> #6049A9 -> #8B78FF
pub const GRAD_PREMIUM_VIOLET: GradientSpec = GradientSpec::three(
    135.0,
    Color32::from_rgb(0x38, 0x2B, 0x69),
    0.55,
    Color32::from_rgb(0x60, 0x49, 0xA9),
    Color32::from_rgb(0x8B, 0x78, 0xFF),
);

/// Dark surface gradient: 145deg, #171D29 -> #111722
pub const GRAD_DARK_SURFACE: GradientSpec = GradientSpec::two(
    145.0,
    Color32::from_rgb(0x17, 0x1D, 0x29),
    Color32::from_rgb(0x11, 0x17, 0x22),
);

/// Paints an angled multi-stop linear gradient inside a rectangular region using a 3x3 GPU mesh
/// (ensures smooth 3-stop interpolation across the diagonal with zero visible banding).
pub fn paint_linear_gradient(painter: &Painter, rect: Rect, spec: GradientSpec) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut mesh = Mesh::default();
    const STEPS: usize = 3;
    for iy in 0..=STEPS {
        let fy = iy as f32 / STEPS as f32;
        let y = rect.top() + rect.height() * fy;
        for ix in 0..=STEPS {
            let fx = ix as f32 / STEPS as f32;
            let x = rect.left() + rect.width() * fx;
            let pos = Pos2::new(x, y);
            mesh.vertices.push(Vertex {
                pos,
                uv: Pos2::ZERO,
                color: spec.sample_at(rect, pos),
            });
        }
    }
    let stride = STEPS + 1;
    for iy in 0..STEPS {
        for ix in 0..STEPS {
            let a = (iy * stride + ix) as u32;
            let b = a + 1;
            let c = ((iy + 1) * stride + ix) as u32;
            let d = c + 1;
            mesh.indices.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Paints a smooth vertical 2-stop gradient using a single 4-vertex `egui::Mesh`.
pub fn paint_vertical_gradient(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex {
        pos: rect.left_top(),
        uv: Pos2::ZERO,
        color: top,
    });
    mesh.vertices.push(Vertex {
        pos: rect.right_top(),
        uv: Pos2::ZERO,
        color: top,
    });
    mesh.vertices.push(Vertex {
        pos: rect.right_bottom(),
        uv: Pos2::ZERO,
        color: bottom,
    });
    mesh.vertices.push(Vertex {
        pos: rect.left_bottom(),
        uv: Pos2::ZERO,
        color: bottom,
    });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

/// Builds a rounded-corner angled linear gradient `Shape` (for background slot replacement).
pub fn build_rounded_gradient_shape(rect: Rect, radius: f32, spec: GradientSpec) -> Shape {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return Shape::Noop;
    }
    let r = radius.clamp(0.0, rect.width().min(rect.height()) * 0.5);
    let mut mesh = Mesh::default();
    let center = rect.center();
    mesh.vertices.push(Vertex {
        pos: center,
        uv: Pos2::ZERO,
        color: spec.sample_at(rect, center),
    });

    const ARC_STEPS: usize = 6;
    let corners = [
        (
            Pos2::new(rect.right() - r, rect.top() + r),
            -std::f32::consts::FRAC_PI_2,
            0.0,
        ),
        (
            Pos2::new(rect.right() - r, rect.bottom() - r),
            0.0,
            std::f32::consts::FRAC_PI_2,
        ),
        (
            Pos2::new(rect.left() + r, rect.bottom() - r),
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        ),
        (
            Pos2::new(rect.left() + r, rect.top() + r),
            std::f32::consts::PI,
            std::f32::consts::PI * 1.5,
        ),
    ];

    for (c, a0, a1) in corners {
        for i in 0..=ARC_STEPS {
            let t = i as f32 / ARC_STEPS as f32;
            let ang = a0 + (a1 - a0) * t;
            let pos = Pos2::new(c.x + r * ang.cos(), c.y + r * ang.sin());
            mesh.vertices.push(Vertex {
                pos,
                uv: Pos2::ZERO,
                color: spec.sample_at(rect, pos),
            });
        }
    }

    let ring_len = mesh.vertices.len() - 1;
    for i in 0..ring_len {
        let cur = (1 + i) as u32;
        let next = (1 + (i + 1) % ring_len) as u32;
        mesh.indices.extend_from_slice(&[0, cur, next]);
    }
    Shape::mesh(mesh)
}

/// Paints a rounded-corner angled linear gradient using a single center-fan `egui::Mesh`.
/// Smooth corners (6 segments per quadrant), zero textures, minimal vertices (~29 verts).
pub fn paint_rounded_gradient(painter: &Painter, rect: Rect, radius: f32, spec: GradientSpec) {
    painter.add(build_rounded_gradient_shape(rect, radius, spec));
}

/// Paints a smooth radial glow around `center` using a single triangle-fan `egui::Mesh`
/// fading from `inner_color` to transparent at `radius`.
pub fn paint_radial_glow(painter: &Painter, center: Pos2, radius: f32, inner_color: Color32) {
    if radius <= 0.5 || inner_color.a() == 0 {
        return;
    }
    const SEGMENTS: usize = 24;
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex {
        pos: center,
        uv: Pos2::ZERO,
        color: inner_color,
    });
    let outer = with_alpha(inner_color, 0);
    for i in 0..SEGMENTS {
        let ang = (i as f32 / SEGMENTS as f32) * std::f32::consts::TAU;
        mesh.vertices.push(Vertex {
            pos: Pos2::new(center.x + radius * ang.cos(), center.y + radius * ang.sin()),
            uv: Pos2::ZERO,
            color: outer,
        });
    }
    for i in 0..SEGMENTS {
        let cur = (1 + i) as u32;
        let next = (1 + (i + 1) % SEGMENTS) as u32;
        mesh.indices.extend_from_slice(&[0, cur, next]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Paints a button surface with a rounded MIDNIGHT PULSE gradient, hover lift, and crisp rim border.
pub fn paint_button_gradient(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    spec: GradientSpec,
    hover_t: f32,
    press_t: f32,
) {
    let lift = hover_t * 0.11 - press_t * 0.12;
    paint_rounded_gradient(painter, rect, radius, spec.adjusted(lift));
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(radius.round() as u8),
        Stroke::new(
            1.0,
            Color32::from_white_alpha((40.0 + hover_t * 36.0) as u8),
        ),
        StrokeKind::Inside,
    );
}

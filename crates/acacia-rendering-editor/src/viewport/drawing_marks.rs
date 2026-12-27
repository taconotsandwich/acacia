macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::Rect;
use super::grid2d::draw_editor_2d_grid;
use super::pixels::{clear_rgba_rect, draw_line, fill_triangle, restore_rgba_rect};

/// What the authoring overlay draws over a frame, in screen pixels and in
/// drawing order. Equal marks paint equal pixels, so marks equal to those
/// painted last need no painting.
#[derive(Clone, Debug, Default, PartialEq)]
#[doc(hidden)]
$test_visibility struct OverlayMarks {
    width: u32,
    height: u32,
    /// Screen pixels per logical pixel, and how many screen pixels thick a
    /// line is painted.
    scale_factor: f32,
    line_px: u32,
    marks: Vec<Mark>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
$test_visibility enum Mark {
    Line {
        from: (i32, i32),
        to: (i32, i32),
        color: [u8; 4],
    },
    Triangle {
        points: [[f32; 2]; 3],
        color: [u8; 4],
    },
    Grid2d {
        rect: Rect,
        pixels_per_unit: Option<f32>,
    },
    /// Show the frame beneath through this rect, removing what was drawn
    /// there before.
    Uncover([u32; 4]),
}

impl OverlayMarks {
    #[doc(hidden)]
    $test_visibility fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            scale_factor: 1.0,
            line_px: 1,
            marks: Vec::new(),
        }
    }

    /// These marks for a window of `scale_factor` screen pixels per logical
    /// pixel: lines are painted that many pixels thick, rounded, and at
    /// least one.
    #[doc(hidden)]
    $test_visibility fn with_scale_factor(mut self, scale_factor: f64) -> Self {
        self.scale_factor = scale_factor as f32;
        self.line_px = scale_factor.round().max(1.0) as u32;
        self
    }

    #[doc(hidden)]
    $test_visibility fn width(&self) -> u32 {
        self.width
    }

    #[doc(hidden)]
    $test_visibility fn height(&self) -> u32 {
        self.height
    }

    /// Whether painting these marks would leave the frame as it was.
    #[doc(hidden)]
    $test_visibility fn is_empty(&self) -> bool {
        self.marks
            .iter()
            .all(|mark| matches!(mark, Mark::Uncover(_)))
    }

    /// Paint the marks over `frame`. An uncovered rect shows `beneath`, or
    /// nothing when the overlay is painted on its own.
    #[doc(hidden)]
    $test_visibility fn paint(&self, frame: &mut [u8], beneath: Option<&[u8]>) {
        for mark in &self.marks {
            match *mark {
                Mark::Line { from, to, color } => {
                    draw_line(frame, self.width, self.height, from, to, color, self.line_px)
                }
                Mark::Triangle { points, color } => {
                    fill_triangle(frame, self.width, self.height, points, color)
                }
                Mark::Grid2d { rect, pixels_per_unit } => {
                    draw_editor_2d_grid(frame, self.width, self.height, rect, self.scale_factor, pixels_per_unit)
                }
                Mark::Uncover(rect) => match beneath {
                    Some(beneath) => {
                        restore_rgba_rect(beneath, frame, self.width, self.height, rect)
                    }
                    None => clear_rgba_rect(frame, self.width, self.height, rect),
                },
            }
        }
    }

    #[doc(hidden)]
    $test_visibility fn line(&mut self, from: (i32, i32), to: (i32, i32), color: [u8; 4]) {
        self.marks.push(Mark::Line { from, to, color });
    }

    /// A filled triangle, its corners in screen pixels.
    #[doc(hidden)]
    $test_visibility fn triangle(&mut self, points: [[f32; 2]; 3], color: [u8; 4]) {
        self.marks.push(Mark::Triangle { points, color });
    }

    /// A line `width` pixels thick, as two triangles so a translucent line
    /// blends each pixel once.
    #[doc(hidden)]
    $test_visibility fn thick_line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: [u8; 4]) {
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let length = dx.hypot(dy);
        if length <= f32::EPSILON || width <= 0.0 {
            return;
        }
        let (nx, ny) = (-dy / length * width * 0.5, dx / length * width * 0.5);
        let a = [from[0] + nx, from[1] + ny];
        let b = [from[0] - nx, from[1] - ny];
        let c = [to[0] - nx, to[1] - ny];
        let d = [to[0] + nx, to[1] + ny];
        self.triangle([a, b, c], color);
        self.triangle([a, c, d], color);
    }

    /// A filled disc of `diameter` pixels, a fan of triangles around its
    /// center.
    #[doc(hidden)]
    $test_visibility fn disc(&mut self, center: [f32; 2], diameter: f32, color: [u8; 4]) {
        let radius = diameter * 0.5;
        if radius <= 0.0 {
            return;
        }
        let rim = disc_rim(center, radius);
        for index in 0..DISC_SEGMENTS {
            self.triangle([center, rim[index], rim[(index + 1) % DISC_SEGMENTS]], color);
        }
    }

    /// A ring of outer `diameter` and `thickness` pixels, a strip of quads
    /// between its outer and inner rim.
    #[doc(hidden)]
    $test_visibility fn ring(&mut self, center: [f32; 2], diameter: f32, thickness: f32, color: [u8; 4]) {
        let outer_radius = diameter * 0.5;
        let inner_radius = (outer_radius - thickness).max(0.0);
        if outer_radius <= 0.0 || thickness <= 0.0 {
            return;
        }
        let outer = disc_rim(center, outer_radius);
        let inner = disc_rim(center, inner_radius);
        for index in 0..DISC_SEGMENTS {
            let next = (index + 1) % DISC_SEGMENTS;
            self.triangle([outer[index], outer[next], inner[next]], color);
            self.triangle([outer[index], inner[next], inner[index]], color);
        }
    }

    #[doc(hidden)]
    $test_visibility fn grid_2d(&mut self, rect: Rect, pixels_per_unit: Option<f32>) {
        self.marks.push(Mark::Grid2d { rect, pixels_per_unit });
    }

    #[doc(hidden)]
    $test_visibility fn uncover(&mut self, rect: [u32; 4]) {
        self.marks.push(Mark::Uncover(rect));
    }

    #[doc(hidden)]
    $test_visibility fn cross(&mut self, x: i32, y: i32, radius: i32, color: [u8; 4]) {
        self.line((x - radius, y), (x + radius, y), color);
        self.line((x, y - radius), (x, y + radius), color);
    }

    #[doc(hidden)]
    $test_visibility fn screen_rect(&mut self, rect: [u32; 4], color: [u8; 4]) {
        let [x, y, w, h] = rect;
        if self.width == 0 || self.height == 0 || w == 0 || h == 0 {
            return;
        }
        let x0 = x.min(self.width - 1) as i32;
        let y0 = y.min(self.height - 1) as i32;
        let x1 = x.saturating_add(w).min(self.width - 1) as i32;
        let y1 = y.saturating_add(h).min(self.height - 1) as i32;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        self.polyline(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], color);
    }

    #[doc(hidden)]
    $test_visibility fn polyline(&mut self, points: &[(i32, i32); 4], color: [u8; 4]) {
        for index in 0..points.len() {
            self.line(points[index], points[(index + 1) % points.len()], color);
        }
    }

    #[doc(hidden)]
    $test_visibility fn projected_polyline(
        &mut self,
        points: &[Option<(i32, i32)>; 4],
        color: [u8; 4],
    ) {
        for index in 0..points.len() {
            if let (Some(a), Some(b)) = (points[index], points[(index + 1) % points.len()]) {
                self.line(a, b, color);
            }
        }
    }
}

/// How many corners a disc or ring rim has.
const DISC_SEGMENTS: usize = 24;

/// The corners of the circle of `radius` around `center`.
fn disc_rim(center: [f32; 2], radius: f32) -> [[f32; 2]; DISC_SEGMENTS] {
    std::array::from_fn(|index| {
        let angle = index as f32 / DISC_SEGMENTS as f32 * std::f32::consts::TAU;
        [center[0] + radius * angle.cos(), center[1] + radius * angle.sin()]
    })
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::time::{Duration, Instant};

use acacia_editor_host::world_view::{OrientationHit, ViewAxis};
use acacia_editor_theme::Rgba8;
use acacia_editor_theme::viewport::{ViewportPalette, rgba_u8, with_alpha};
use glam::{Quat, Vec2, Vec3};

use super::ViewportRenderer;
use super::camera::PITCH_LIMIT;
use super::drawing::OverlayMarks;

/// The diameter of the widget and of the backdrop behind it while hovered,
/// in logical pixels.
pub const WIDGET_PX: f32 = 80.0;
/// The shortest side, in logical pixels, of a view that shows the widget:
/// a smaller view keeps its corner for the scene.
pub const MIN_VIEW_PX: f32 = 3.0 * WIDGET_PX;
/// The gap between the widget and the view's right edge, in logical pixels.
pub const WIDGET_RIGHT_PX: f32 = 8.0;
/// The widget's top edge, below the view's top-right toolbar, in logical
/// pixels.
pub const WIDGET_TOP_PX: f32 = 44.0;
/// How far from the widget's centre the disc of an axis across the view
/// sits, in logical pixels.
pub const AXIS_REACH_PX: f32 = 30.0;
/// The width of a positive axis's arm, in logical pixels.
const ARM_PX: f32 = 2.0;
/// The diameter of a positive axis's disc, in logical pixels.
pub const POSITIVE_DISC_PX: f32 = 14.0;
/// The diameter of a negative axis's disc, in logical pixels.
pub const NEGATIVE_DISC_PX: f32 = 10.0;
/// The opacity of a negative axis's disc.
pub const NEGATIVE_DISC_ALPHA: f32 = 0.45;
/// The stroke of an axis letter, in logical pixels.
const LETTER_STROKE_PX: f32 = 1.5;
/// Half the height of an axis letter, in logical pixels.
const LETTER_HALF_HEIGHT_PX: f32 = 3.5;
/// Half the width of an axis letter, in logical pixels.
const LETTER_HALF_WIDTH_PX: f32 = 3.0;
/// The opacity of `--text` in the backdrop, which is `--bg-hover`.
pub const BACKDROP_ALPHA: f32 = 0.06;
/// How far a hovered disc's color mixes toward white.
pub const HOVER_MIX: f32 = 0.4;
/// How long a click on a disc takes to turn the view.
pub const VIEW_TURN: Duration = Duration::from_millis(180);
/// The cosine below which the view no longer faces an axis.
const FACING_COS: f32 = 0.999;
/// The segments a disc is filled with.
const DISC_SEGMENTS: usize = 24;

const AXES: [ViewAxis; 6] = [
    ViewAxis::PosX,
    ViewAxis::NegX,
    ViewAxis::PosY,
    ViewAxis::NegY,
    ViewAxis::PosZ,
    ViewAxis::NegZ,
];

/// A turn of the editor camera's yaw and pitch toward an axis.
#[derive(Clone, Copy, Debug)]
pub(super) struct ViewTurn {
    from: (f32, f32),
    to: (f32, f32),
    started: Instant,
}

/// An axis's disc on screen, in buffer pixels.
#[derive(Clone, Copy, Debug)]
pub(super) struct AxisDisc {
    pub(super) axis: ViewAxis,
    pub(super) centre: Vec2,
    pub(super) radius: f32,
    /// How far the axis points away from the viewer, in `-1..=1`.
    depth: f32,
}

impl ViewportRenderer {
    /// Whether the widget shows: in a 3D view at least [`MIN_VIEW_PX`] on
    /// each side.
    fn orientation_visible(&self) -> bool {
        let shortest = self.width.min(self.height) as f32 / self.scale_factor as f32;
        self.view_3d.is_some() && !self.editor_2d_view_requested() && shortest >= MIN_VIEW_PX
    }

    /// The widget's centre, in buffer pixels.
    pub(super) fn orientation_centre(&self) -> Vec2 {
        let scale = self.scale_factor as f32;
        let half = WIDGET_PX * 0.5;
        Vec2::new(
            self.width as f32 - (WIDGET_RIGHT_PX + half) * scale,
            (WIDGET_TOP_PX + half) * scale,
        )
    }

    /// The six axis discs, back to front.
    pub(super) fn orientation_discs(&self) -> Vec<AxisDisc> {
        let scale = self.scale_factor as f32;
        let centre = self.orientation_centre();
        let to_view = self.editor_camera.rotation().inverse();
        let mut discs: Vec<AxisDisc> = AXES
            .iter()
            .map(|&axis| {
                let view = to_view * direction(axis);
                // The camera looks down its +Z with +Y up, so its +X is the
                // screen's left.
                let offset = Vec2::new(-view.x, -view.y) * AXIS_REACH_PX * scale;
                let diameter = if positive(axis) {
                    POSITIVE_DISC_PX
                } else {
                    NEGATIVE_DISC_PX
                };
                AxisDisc {
                    axis,
                    centre: centre + offset,
                    radius: diameter * 0.5 * scale,
                    depth: view.z,
                }
            })
            .collect();
        discs.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        discs
    }

    /// The part of the orientation widget at `(x, y)`, in buffer pixels:
    /// the frontmost disc there, else the widget's backdrop. `None` off the
    /// widget and in the 2D view.
    #[doc(hidden)]
    pub fn orientation_at(&self, x: f64, y: f64) -> Option<OrientationHit> {
        if !self.orientation_visible() {
            return None;
        }
        let point = Vec2::new(x as f32, y as f32);
        if let Some(disc) = self
            .orientation_discs()
            .iter()
            .rev()
            .find(|disc| disc.centre.distance(point) <= disc.radius)
        {
            return Some(OrientationHit::Axis(disc.axis));
        }
        let radius = WIDGET_PX * 0.5 * self.scale_factor as f32;
        (self.orientation_centre().distance(point) <= radius).then_some(OrientationHit::Widget)
    }

    /// Turn the view over [`VIEW_TURN`] to look down `axis` at its pivot,
    /// from the side `axis` points to, or down the opposite axis when the
    /// view already faces `axis`. The projection and the pivot distance
    /// stay as they are.
    pub fn align_view(&mut self, axis: ViewAxis) {
        let axis = if self.faces(axis) { axis.opposite() } else { axis };
        let (yaw, pitch) = self.editor_camera.angles();
        let (to_yaw, to_pitch) = view_angles(axis);
        self.view_turn = Some(ViewTurn {
            from: (yaw, pitch),
            to: (yaw + wrap_angle(to_yaw - yaw), to_pitch),
            started: Instant::now(),
        });
    }

    /// Whether the view faces `axis`, or will once its turn ends.
    pub(super) fn faces(&self, axis: ViewAxis) -> bool {
        let (yaw, pitch) = self
            .view_turn
            .as_ref()
            .map_or_else(|| self.editor_camera.angles(), |turn| turn.to);
        let looking = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch) * Vec3::Z;
        looking.dot(-direction(axis)) >= FACING_COS
    }

    /// Whether the view is turning, so further frames are due.
    pub(super) fn view_turning(&self) -> bool {
        self.view_turn.is_some()
    }

    /// Move the running view turn on to `now`, ending it once its time is
    /// up.
    pub(super) fn advance_view_turn(&mut self, now: Instant) {
        let Some(turn) = self.view_turn else {
            return;
        };
        let elapsed = now.saturating_duration_since(turn.started).as_secs_f32();
        let progress = elapsed / VIEW_TURN.as_secs_f32();
        if progress >= 1.0 {
            self.editor_camera.set_angles(turn.to.0, turn.to.1);
            self.view_turn = None;
            return;
        }
        let eased = ease(progress);
        self.editor_camera.set_angles(
            turn.from.0 + (turn.to.0 - turn.from.0) * eased,
            turn.from.1 + (turn.to.1 - turn.from.1) * eased,
        );
    }

    /// Stop the running view turn where it is.
    pub(super) fn stop_view_turn(&mut self) {
        self.view_turn = None;
    }

    /// Draw the widget in the 3D view's top-right corner: a 2px arm and a
    /// lettered disc for each positive axis, a faded disc for each negative
    /// one, back to front. While hovered, a `--bg-hover` backdrop sits
    /// behind it and the disc under the pointer mixes toward white.
    pub(super) fn draw_orientation_widget(&self, marks: &mut OverlayMarks) {
        if !self.orientation_visible() {
            return;
        }
        let palette = ViewportPalette::from_theme();
        let scale = self.scale_factor as f32;
        let centre = self.orientation_centre();
        let hovered = self
            .hover_point
            .and_then(|(x, y)| self.orientation_at(f64::from(x), f64::from(y)));
        if hovered.is_some() {
            let backdrop = rgba_u8(with_alpha(palette.text, BACKDROP_ALPHA));
            fill_disc(marks, centre, WIDGET_PX * 0.5 * scale, backdrop);
        }
        for disc in self.orientation_discs() {
            let mut color = axis_color(&palette, disc.axis);
            if hovered == Some(OrientationHit::Axis(disc.axis)) {
                color = toward_white(color, HOVER_MIX);
            }
            if positive(disc.axis) {
                stroke(marks, centre, disc.centre, ARM_PX * scale, rgba_u8(color));
                fill_disc(marks, disc.centre, disc.radius, rgba_u8(color));
                letter(marks, disc.axis, disc.centre, scale, rgba_u8(palette.bg_canvas));
            } else {
                let color = with_alpha(color, NEGATIVE_DISC_ALPHA);
                fill_disc(marks, disc.centre, disc.radius, rgba_u8(color));
            }
        }
    }
}

/// The world direction `axis` points.
pub(super) fn direction(axis: ViewAxis) -> Vec3 {
    match axis {
        ViewAxis::PosX => Vec3::X,
        ViewAxis::NegX => Vec3::NEG_X,
        ViewAxis::PosY => Vec3::Y,
        ViewAxis::NegY => Vec3::NEG_Y,
        ViewAxis::PosZ => Vec3::Z,
        ViewAxis::NegZ => Vec3::NEG_Z,
    }
}

fn positive(axis: ViewAxis) -> bool {
    matches!(axis, ViewAxis::PosX | ViewAxis::PosY | ViewAxis::PosZ)
}

/// The editor camera's yaw and pitch that look down `axis` from the side it
/// points to. The camera looks down its +Z, turned by yaw about Y, then
/// pitch about X; straight up and down stop at the camera's pitch limit,
/// with -Z at the top of the view.
pub(super) fn view_angles(axis: ViewAxis) -> (f32, f32) {
    match axis {
        ViewAxis::PosX => (-FRAC_PI_2, 0.0),
        ViewAxis::NegX => (FRAC_PI_2, 0.0),
        ViewAxis::PosY => (PI, PITCH_LIMIT),
        ViewAxis::NegY => (PI, -PITCH_LIMIT),
        ViewAxis::PosZ => (PI, 0.0),
        ViewAxis::NegZ => (0.0, 0.0),
    }
}

/// `angle` wrapped into `-PI..PI`, so a turn takes the short way round.
pub(super) fn wrap_angle(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// The editor's standard ease, `cubic-bezier(.2, .7, .2, 1)`, at
/// `progress` through the motion.
pub(super) fn ease(progress: f32) -> f32 {
    let bezier = |t: f32, first: f32, second: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * first + 3.0 * u * t * t * second + t * t * t
    };
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        let mid = (low + high) * 0.5;
        if bezier(mid, 0.2, 0.2) < progress {
            low = mid;
        } else {
            high = mid;
        }
    }
    bezier((low + high) * 0.5, 0.7, 1.0)
}

fn axis_color(palette: &ViewportPalette, axis: ViewAxis) -> Rgba8 {
    match axis {
        ViewAxis::PosX | ViewAxis::NegX => palette.axis_x,
        ViewAxis::PosY | ViewAxis::NegY => palette.axis_y,
        ViewAxis::PosZ | ViewAxis::NegZ => palette.axis_z,
    }
}

/// `color` mixed `amount` of the way toward white, keeping its opacity.
pub(super) fn toward_white(color: Rgba8, amount: f32) -> Rgba8 {
    let mix = |channel: u8| (f32::from(channel) + (255.0 - f32::from(channel)) * amount).round() as u8;
    Rgba8::new(mix(color.red), mix(color.green), mix(color.blue), color.alpha)
}

fn fill_disc(marks: &mut OverlayMarks, centre: Vec2, radius: f32, color: [u8; 4]) {
    let rim = |index: usize| {
        let angle = index as f32 / DISC_SEGMENTS as f32 * TAU;
        (centre + Vec2::new(angle.cos(), angle.sin()) * radius).to_array()
    };
    for index in 0..DISC_SEGMENTS {
        marks.triangle([centre.to_array(), rim(index), rim(index + 1)], color);
    }
}

/// A straight stroke `width` wide from `from` to `to`.
fn stroke(marks: &mut OverlayMarks, from: Vec2, to: Vec2, width: f32, color: [u8; 4]) {
    let along = to - from;
    if along.length_squared() == 0.0 {
        return;
    }
    let side = along.perp().normalize() * (width * 0.5);
    let [a, b, c, d] = [from + side, to + side, to - side, from - side].map(Vec2::to_array);
    marks.triangle([a, b, c], color);
    marks.triangle([a, c, d], color);
}

/// The letter of a positive axis, stroked over its disc at `centre`.
fn letter(marks: &mut OverlayMarks, axis: ViewAxis, centre: Vec2, scale: f32, color: [u8; 4]) {
    // Corners of the letter's box, y down: -1 is the top or left edge.
    let strokes: &[[(f32, f32); 2]] = match axis {
        ViewAxis::PosX => &[[(-1.0, -1.0), (1.0, 1.0)], [(-1.0, 1.0), (1.0, -1.0)]],
        ViewAxis::PosY => &[
            [(-1.0, -1.0), (0.0, 0.0)],
            [(1.0, -1.0), (0.0, 0.0)],
            [(0.0, 0.0), (0.0, 1.0)],
        ],
        ViewAxis::PosZ => &[
            [(-1.0, -1.0), (1.0, -1.0)],
            [(1.0, -1.0), (-1.0, 1.0)],
            [(-1.0, 1.0), (1.0, 1.0)],
        ],
        ViewAxis::NegX | ViewAxis::NegY | ViewAxis::NegZ => &[],
    };
    let half = Vec2::new(LETTER_HALF_WIDTH_PX, LETTER_HALF_HEIGHT_PX) * scale;
    for &[(ax, ay), (bx, by)] in strokes {
        stroke(
            marks,
            centre + Vec2::new(ax, ay) * half,
            centre + Vec2::new(bx, by) * half,
            LETTER_STROKE_PX * scale,
            color,
        );
    }
}

use acacia_core::engine::ToGlam;
macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::{Rect, GizmoTool};
use acacia_editor_theme::TEXT;
use acacia_editor_theme::viewport::{AXIS_X, AXIS_Y, AXIS_Z, GIZMO_2D_LENGTH_PX, rgba_u8};

use super::ViewportRenderer;
use super::drawing::OverlayMarks;

#[doc(hidden)]
$test_visibility const EDITOR_GIZMO_2D_X: [u8; 4] = rgba_u8(AXIS_X);
#[doc(hidden)]
$test_visibility const EDITOR_GIZMO_2D_Y: [u8; 4] = rgba_u8(AXIS_Y);
/// The rotate ring turns the node about Z, so it takes the Z axis colour the
/// 3D handles use.
#[doc(hidden)]
$test_visibility const EDITOR_GIZMO_2D_Z: [u8; 4] = rgba_u8(AXIS_Z);
/// The origin cross, in the text color the gizmo's center handle takes.
#[doc(hidden)]
$test_visibility const EDITOR_GIZMO_2D_ORIGIN: [u8; 4] = rgba_u8(TEXT);
#[doc(hidden)]
$test_visibility const EDITOR_GIZMO_2D_LENGTH_PX: f32 = GIZMO_2D_LENGTH_PX;
#[doc(hidden)]
$test_visibility const EDITOR_GIZMO_2D_ROTATE_RADIUS_PX: f32 = EDITOR_GIZMO_2D_LENGTH_PX * 0.90;
#[doc(hidden)]
$test_visibility const EDITOR_GIZMO_2D_TIP_PX: f32 = 6.0;
/// Chords the rotate ring is drawn with: short enough that the ring reads
/// as round at its radius.
#[doc(hidden)]
$test_visibility const EDITOR_GIZMO_2D_RING_SEGMENTS: usize = 64;

impl ViewportRenderer {
    /// Draw the 2D view's gizmo at an extension's anchor or on the
    /// selected node.
    #[doc(hidden)]
    $test_visibility fn draw_2d_gizmo(&self, marks: &mut OverlayMarks, rect: Rect) {
        let Some(target) = self.gizmo_target() else {
            return;
        };
        let origin = target.pose.position;
        let camera = acacia_gizmos::GizmoCameraView::orthographic_2d(
            rect.center().to_glam(),
            rect.height(),
            glam::Vec2::new(self.width.max(1) as f32, self.height.max(1) as f32),
        );
        let Some(point) = camera.world_to_screen(origin.to_glam()) else {
            return;
        };
        let (x, y) = (point.x.round() as i32, point.y.round() as i32);
        // Sizes are logical pixels; the frame is in viewport pixels.
        let scale = self.scale_factor as f32;
        let origin_radius = (4.0 * scale).round() as i32;
        if target.tool == GizmoTool::Rotate {
            // A flat view turns a node about the one axis it looks down, so
            // the rotate handle is the ring around it, grabbed anywhere.
            draw_ring(marks, (x, y), EDITOR_GIZMO_2D_ROTATE_RADIUS_PX * scale, EDITOR_GIZMO_2D_Z);
            marks.cross(x, y, origin_radius, EDITOR_GIZMO_2D_ORIGIN);
            return;
        }
        let x_end = (x as f32 + EDITOR_GIZMO_2D_LENGTH_PX * scale).round() as i32;
        let y_end = (y as f32 - EDITOR_GIZMO_2D_LENGTH_PX * scale).round() as i32;
        let tip = (EDITOR_GIZMO_2D_TIP_PX * scale).round() as i32;
        marks.line((x, y), (x_end, y), EDITOR_GIZMO_2D_X);
        marks.line((x_end, y), (x_end - tip, y - tip), EDITOR_GIZMO_2D_X);
        marks.line((x_end, y), (x_end - tip, y + tip), EDITOR_GIZMO_2D_X);
        marks.line((x, y), (x, y_end), EDITOR_GIZMO_2D_Y);
        marks.line((x, y_end), (x - tip, y_end + tip), EDITOR_GIZMO_2D_Y);
        marks.line((x, y_end), (x + tip, y_end + tip), EDITOR_GIZMO_2D_Y);
        marks.cross(x, y, origin_radius, EDITOR_GIZMO_2D_ORIGIN);
    }
}

/// A circle of `radius` pixels around `center`, drawn as chords.
#[doc(hidden)]
$test_visibility fn draw_ring(marks: &mut OverlayMarks, center: (i32, i32), radius: f32, color: [u8; 4]) {
    let point = |index: usize| {
        let angle = index as f32 / EDITOR_GIZMO_2D_RING_SEGMENTS as f32 * std::f32::consts::TAU;
        (
            (center.0 as f32 + radius * angle.cos()).round() as i32,
            (center.1 as f32 - radius * angle.sin()).round() as i32,
        )
    };
    for index in 0..EDITOR_GIZMO_2D_RING_SEGMENTS {
        marks.line(point(index), point(index + 1), color);
    }
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));

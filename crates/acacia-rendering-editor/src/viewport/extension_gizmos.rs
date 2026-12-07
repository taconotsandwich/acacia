use glam::Vec3;

use super::ViewportRenderer;
use super::drawing::OverlayMarks;
use acacia_editor_host::viewport_contract::{GizmoLine, GizmoPoint};

/// Half the side, in pixels, of the square a gizmo point draws.
const POINT_HALF_SIZE: i32 = 3;

impl ViewportRenderer {
    /// Replace the segments and points edit-mode gizmo drawers drew. They
    /// show from the next frame this renderer presents.
    pub fn set_extension_gizmos(&mut self, lines: Vec<GizmoLine>, points: Vec<GizmoPoint>) {
        self.extension_gizmos = lines;
        self.extension_gizmo_points = points;
    }

    /// Draw the gizmo drawers' segments and points through the camera the
    /// scene view draws its 3D world from, under the selection outline.
    pub(super) fn draw_extension_gizmos(&self, marks: &mut OverlayMarks) {
        if self.extension_gizmos.is_empty() && self.extension_gizmo_points.is_empty() {
            return;
        }
        let view_proj = self.editor_view_projection_3d();
        for line in &self.extension_gizmos {
            let from = self.project_to_screen(Vec3::from_array(line.from), view_proj);
            let to = self.project_to_screen(Vec3::from_array(line.to), view_proj);
            if let (Some(from), Some(to)) = (from, to) {
                marks.line(from, to, line.rgba);
            }
        }
        for point in &self.extension_gizmo_points {
            let Some((x, y)) = self.project_to_screen(Vec3::from_array(point.position), view_proj) else {
                continue;
            };
            let y_start = y - POINT_HALF_SIZE;
            for offset in 0..=(POINT_HALF_SIZE * 2) {
                marks.line(
                    (x - POINT_HALF_SIZE, y_start + offset),
                    (x + POINT_HALF_SIZE, y_start + offset),
                    point.rgba,
                );
            }
        }
    }
}

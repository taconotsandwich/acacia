use acacia_editor_theme::viewport::SCRIPT_GIZMO_POINT_SIZE_PX;
use glam::Vec3;

use super::ViewportRenderer;
use super::drawing::OverlayMarks;
use acacia_editor_host::viewport_contract::{GizmoLine, GizmoPoint};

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
            // A square `SCRIPT_GIZMO_POINT_SIZE_PX` logical pixels wide,
            // centred on the point's pixel.
            let half = SCRIPT_GIZMO_POINT_SIZE_PX * self.scale_factor as f32 * 0.5;
            let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
            let [left, top, right, bottom] = [cx - half, cy - half, cx + half, cy + half];
            marks.triangle([[left, top], [right, top], [right, bottom]], point.rgba);
            marks.triangle([[left, top], [right, bottom], [left, bottom]], point.rgba);
        }
    }
}

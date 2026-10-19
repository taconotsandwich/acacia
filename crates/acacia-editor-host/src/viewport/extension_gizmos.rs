use glam::Vec3;

use super::drawing::OverlayMarks;
use super::ViewportRenderer;
use crate::viewport_contract::GizmoLine;

impl ViewportRenderer {
    /// Replace the segments edit-mode gizmo drawers drew. They show from the
    /// next frame this renderer presents.
    pub fn set_extension_gizmos(&mut self, lines: Vec<GizmoLine>) {
        self.extension_gizmos = lines;
    }

    #[cfg(test)]
    pub(crate) fn extension_gizmos(&self) -> &[GizmoLine] {
        &self.extension_gizmos
    }

    /// Draw the gizmo drawers' segments through the camera the scene view
    /// draws its 3D world from, under the selection outline.
    pub(super) fn draw_extension_gizmos(&self, marks: &mut OverlayMarks) {
        if self.extension_gizmos.is_empty() {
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
    }
}

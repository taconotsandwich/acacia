use glam::Vec3;

use super::drawing::OverlayMarks;
use super::ViewportRenderer;
use crate::viewport_contract::GizmoLine;

impl ViewportRenderer {
    /// The world ray (origin, normalized direction) through render-buffer
    /// pixel `(x, y)`, from the camera the view draws its 3D world from.
    pub fn ray_at(&self, x: f32, y: f32) -> ([f32; 3], [f32; 3]) {
        let (origin, direction) = self.camera_ray(x, y);
        (origin.to_array(), direction.to_array())
    }

    /// Replace the lines the active editor tool draws over the view.
    pub fn set_tool_lines(&mut self, lines: Vec<GizmoLine>) {
        self.tool_lines = lines;
    }

    pub(super) fn draw_tool_lines(&self, marks: &mut OverlayMarks) {
        if self.tool_lines.is_empty() {
            return;
        }
        let view_proj = self.editor_view_projection_3d();
        for line in &self.tool_lines {
            let from = self.project_to_screen(Vec3::from_array(line.from), view_proj);
            let to = self.project_to_screen(Vec3::from_array(line.to), view_proj);
            if let (Some(from), Some(to)) = (from, to) {
                marks.line(from, to, line.rgba);
            }
        }
    }
}

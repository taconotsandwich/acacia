#[cfg(test)]
#[path = "../tests/viewport/guides/mod.rs"]
mod tests;

macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use super::ViewportRenderer;
use super::drawing::OverlayMarks;

#[doc(hidden)]
$test_visibility const EDITOR_GUIDE_CAMERA: [u8; 4] = [86, 166, 255, 190];
#[doc(hidden)]
$test_visibility const EDITOR_GUIDE_CAMERA_SELECTED: [u8; 4] = [122, 210, 255, 255];

impl ViewportRenderer {
    /// Draw the camera guides of the active view, then the extensions'
    /// guides. The 2D view draws its cameras' rectangles; the 3D view draws
    /// its cameras, lights and baked lighting.
    #[doc(hidden)]
    $test_visibility fn draw_authoring_guides(&self, marks: &mut OverlayMarks) {
        let selected = self.selected_entity();
        if let (Some(rect), Some(view)) = (self.editor_2d_view_rect(), &self.view_2d) {
            for (entity, camera_rect) in view.camera_guides(&self.app.world, self.view_size()) {
                let color = if Some(entity) == selected {
                    EDITOR_GUIDE_CAMERA_SELECTED
                } else {
                    EDITOR_GUIDE_CAMERA
                };
                self.draw_world_rect_2d(marks, rect, camera_rect, color);
            }
        } else if let Some(view) = &self.view_3d {
            let view_proj = self.editor_view_projection_3d();
            let mut painter = super::extension_context::GuidePainter::new(self, marks);
            view.draw_guides(&self.app.world, selected, view_proj, &mut painter);
        }
        let mut painter = super::extension_context::GuidePainter::new(self, marks);
        self.draw_extension_guides(&mut painter);
    }

    #[doc(hidden)]
    $test_visibility fn viewport_authoring_frame_rect(&self) -> Option<[u32; 4]> {
        if self.width < 3 || self.height < 3 {
            return None;
        }
        Some([
            4.min(self.width - 1),
            4.min(self.height - 1),
            self.width.saturating_sub(9).max(1),
            self.height.saturating_sub(9).max(1),
        ])
    }
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));

macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::Entity;
use acacia_editor_protocol::viewport::GizmoKind;
use acacia_editor_theme::viewport::rgba_u8;

use super::ViewportRenderer;
use super::drawing::OverlayMarks;

impl ViewportRenderer {
    /// Draw the camera guides of the active view, then the extensions'
    /// guides. The 2D view draws its cameras' rectangles while cameras
    /// show; the 3D view draws its cameras, lights and baked lighting.
    /// Guides take the palette's guide color, and the accent for every
    /// selected node.
    #[doc(hidden)]
    $test_visibility fn draw_authoring_guides(&self, marks: &mut OverlayMarks) {
        let selection: Vec<Entity> = self.selected_entities().collect();
        let palette = self.palette();
        let camera = self.gizmo_camera_view();
        if let (Some(rect), Some(view)) = (self.editor_2d_view_rect(), &self.view_2d) {
            if self.shows_gizmo(GizmoKind::Camera) {
                for (entity, camera_rect) in view.camera_guides(&self.app.world, self.view_size()) {
                    let color = rgba_u8(palette.guide(selection.contains(&entity)));
                    self.draw_world_rect_2d(marks, rect, camera_rect, color);
                }
            }
        } else if let Some(view) = &self.view_3d {
            let mut painter = super::extension_context::GuidePainter::new(self, marks, &camera);
            view.draw_guides(&self.app.world, &selection, camera.view_proj, &palette, &mut painter);
        }
        let mut painter = super::extension_context::GuidePainter::new(self, marks, &camera);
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

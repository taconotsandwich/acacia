use acacia_core::Entity;
use acacia_ecs::GlobalTransform3D;
use acacia_render3d::components::MeshFilter3D;
use glam::{Mat4, Vec3};

use super::ViewportRenderer;
use super::drawing::{OverlayMarks, project_world_point};
#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::picking2d;
use super::selection::VIEWPORT_SELECTION_ACCENT_RGBA;

impl ViewportRenderer {
    /// Outline the selected node's mesh bounds or sprite quad, through the
    /// camera the scene view draws its 3D world from: in the 2D view that
    /// camera shows the z = 0 plane as the 2D layer does.
    pub(super) fn draw_selection_overlay(&self, marks: &mut OverlayMarks) {
        let Some(entity) = self.selected_entity() else {
            return;
        };
        let view_proj = self.editor_view_projection_3d();
        self.draw_mesh_outline(marks, entity, view_proj);
        self.draw_sprite_outline(marks, entity, view_proj);
    }

    fn draw_mesh_outline(&self, marks: &mut OverlayMarks, entity: Entity, view_proj: Mat4) {
        let Some(filter) = self.app.world.get_component::<MeshFilter3D>(entity) else {
            return;
        };
        let Some(mesh) = filter.mesh.get() else {
            return;
        };
        let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity) else {
            return;
        };
        let min = Vec3::from_array(mesh.bounds.min);
        let max = Vec3::from_array(mesh.bounds.max);
        let corners = [
            Vec3::new(min.x, min.y, min.z),
            Vec3::new(max.x, min.y, min.z),
            Vec3::new(max.x, max.y, min.z),
            Vec3::new(min.x, max.y, min.z),
            Vec3::new(min.x, min.y, max.z),
            Vec3::new(max.x, min.y, max.z),
            Vec3::new(max.x, max.y, max.z),
            Vec3::new(min.x, max.y, max.z),
        ];
        let projected = corners.map(|corner| {
            self.project_to_screen(
                transform.position + transform.rotation * (corner * transform.scale),
                view_proj,
            )
        });
        const EDGES: [(usize, usize); 12] = [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 0),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ];
        for (a, b) in EDGES {
            if let (Some(a), Some(b)) = (projected[a], projected[b]) {
                marks.line(a, b, VIEWPORT_SELECTION_ACCENT_RGBA);
            }
        }
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    fn draw_sprite_outline(&self, marks: &mut OverlayMarks, entity: Entity, view_proj: Mat4) {
        let Some(corners) = picking2d::sprite_corners(self, entity) else {
            return;
        };
        let projected = corners.map(|corner| self.project_to_screen(corner.extend(0.0), view_proj));
        for index in 0..projected.len() {
            let next = (index + 1) % projected.len();
            if let (Some(a), Some(b)) = (projected[index], projected[next]) {
                marks.line(a, b, VIEWPORT_SELECTION_ACCENT_RGBA);
            }
        }
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    fn draw_sprite_outline(&self, marks: &mut OverlayMarks, entity: Entity, view_proj: Mat4) {
        let _ = (marks, entity, view_proj);
    }

    pub(super) fn project_to_screen(&self, world: Vec3, view_proj: Mat4) -> Option<(i32, i32)> {
        project_world_point(
            world,
            view_proj,
            self.width.max(1) as f32,
            self.height.max(1) as f32,
        )
    }
}

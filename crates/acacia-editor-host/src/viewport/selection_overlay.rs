use acacia_ecs::GlobalTransform3D;
use acacia_render3d::components::MeshFilter3D;
use acacia_render3d::{Camera3D, Projection};
use glam::camera::rh::proj::directx::perspective;
use glam::camera::rh::view::look_at_mat4;
use glam::Vec3;

use super::drawing::{draw_line, project_world_point};
use super::selection::VIEWPORT_SELECTION_ACCENT_RGBA;
use super::ViewportRenderer;

impl ViewportRenderer {
    pub(super) fn draw_selection_overlay(&self, frame: &mut [u8]) {
        let Some(entity) = self.selected_entity() else {
            return;
        };
        let Some(filter) = self.app.world.get_component::<MeshFilter3D>(entity) else {
            return;
        };
        let Some(mesh) = filter.mesh.get() else {
            return;
        };
        let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity) else {
            return;
        };
        let width = self.width.max(1) as f32;
        let height = self.height.max(1) as f32;
        let aspect = width / height;
        let camera_transform = self.editor_camera.global_transform();
        let camera = self.app.world.get_component::<Camera3D>(self.camera);
        let projection = match camera.as_ref() {
            Some(camera) => match &camera.projection {
                Projection::Perspective {
                    fov_y, near, far, ..
                } => perspective(*fov_y, aspect, *near, *far),
                _ => camera.projection_matrix(),
            },
            None => perspective(std::f32::consts::FRAC_PI_4, aspect, 0.1, 1000.0),
        };
        let view = camera
            .as_ref()
            .map(|camera| camera.view_matrix(&camera_transform))
            .unwrap_or_else(|| {
                look_at_mat4(
                    camera_transform.position,
                    self.editor_camera.target(),
                    camera_transform.rotation * Vec3::Y,
                )
            });
        let view_proj = projection * view;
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
            let world = transform.position + transform.rotation * (corner * transform.scale);
            project_world_point(world, view_proj, width, height)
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
                draw_line(
                    frame,
                    self.width,
                    self.height,
                    a,
                    b,
                    VIEWPORT_SELECTION_ACCENT_RGBA,
                );
            }
        }
    }
}

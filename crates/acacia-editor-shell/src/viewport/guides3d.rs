use acacia_ecs::GlobalTransform3D;
use acacia_render::camera::{Camera3D, Projection};
use glam::{Mat4, Vec3};

#[cfg(feature = "editor-package-acacia-ui")]
use super::drawing::draw_projected_polyline;
use super::drawing::{draw_line, project_world_point};
use super::ViewportRenderer;

impl ViewportRenderer {
    pub(super) fn editor_view_projection_3d(&self) -> Option<Mat4> {
        let width = self.width.max(1) as f32;
        let height = self.height.max(1) as f32;
        let aspect = width / height;
        let camera_transform = self.editor_camera.global_transform();
        let camera = self.app.world.get_component::<Camera3D>(self.camera);
        let projection = match camera {
            Some(camera) => match &camera.projection {
                Projection::Perspective {
                    fov_y, near, far, ..
                } => Mat4::perspective_rh(*fov_y, aspect, *near, *far),
                _ => camera.projection_matrix(),
            },
            None => Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, aspect, 0.1, 1000.0),
        };
        let view = camera
            .map(|camera| camera.view_matrix(&camera_transform))
            .unwrap_or_else(|| {
                Mat4::look_at_rh(
                    camera_transform.position,
                    self.editor_camera.target(),
                    camera_transform.rotation * Vec3::Y,
                )
            });
        Some(projection * view)
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn draw_canvas3d_rect(
        &self,
        frame: &mut [u8],
        transform: &GlobalTransform3D,
        world_size: [f32; 2],
        view_proj: Mat4,
        color: [u8; 4],
    ) {
        let half_w = world_size[0].max(0.0001) * 0.5;
        let half_h = world_size[1].max(0.0001) * 0.5;
        let local = [
            Vec3::new(-half_w, -half_h, 0.0),
            Vec3::new(half_w, -half_h, 0.0),
            Vec3::new(half_w, half_h, 0.0),
            Vec3::new(-half_w, half_h, 0.0),
        ];
        let points = local.map(|point| {
            let world = transform.position + transform.rotation * (point * transform.scale);
            project_world_point(
                world,
                view_proj,
                self.width.max(1) as f32,
                self.height.max(1) as f32,
            )
        });
        draw_projected_polyline(frame, self.width, self.height, &points, color);
    }

    pub(super) fn draw_camera3d_frustum(
        &self,
        frame: &mut [u8],
        camera: &Camera3D,
        transform: &GlobalTransform3D,
        editor_view_proj: Mat4,
        width: f32,
        height: f32,
        color: [u8; 4],
    ) {
        let camera_view_proj = camera.projection_matrix() * camera.view_matrix(transform);
        let inv = camera_view_proj.inverse();
        let corners = [
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(-1.0, 1.0, 0.0),
            Vec3::new(-1.0, -1.0, 1.0),
            Vec3::new(1.0, -1.0, 1.0),
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(-1.0, 1.0, 1.0),
        ];
        let projected = corners.map(|corner| {
            project_world_point(inv.project_point3(corner), editor_view_proj, width, height)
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
                draw_line(frame, self.width, self.height, a, b, color);
            }
        }
    }
}

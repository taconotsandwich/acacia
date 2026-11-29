use acacia_ecs::GlobalTransform3D;
use glam::{Mat4, Vec3};

use super::ViewportRenderer;
use super::drawing::{OverlayMarks, project_world_point};

impl ViewportRenderer {
    /// The view-projection the scene view draws its 3D world with; the
    /// identity without a package that draws 3D.
    pub(super) fn editor_view_projection_3d(&self) -> Mat4 {
        self.view_3d.as_ref().map_or(Mat4::IDENTITY, |view| {
            view.view_projection(self.editor_view_pose())
        })
    }

    pub(super) fn draw_canvas3d_rect(
        &self,
        marks: &mut OverlayMarks,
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
        marks.projected_polyline(&points, color);
    }
}

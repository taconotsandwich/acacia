use acacia_core::engine::ToGlam;
use acacia_ecs::WorldTransform3D;
use acacia_gizmos::GizmoCameraView;
use glam::Vec3;

use super::ViewportRenderer;
use super::drawing::OverlayMarks;

impl ViewportRenderer {
    pub(super) fn draw_canvas3d_rect(
        &self,
        marks: &mut OverlayMarks,
        transform: &WorldTransform3D,
        world_size: [f32; 2],
        camera: &GizmoCameraView,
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
            let world =
                transform.position().to_glam() + transform.rotation().to_glam() * (point * transform.scale().to_glam());
            camera
                .world_to_screen(world)
                .map(|screen| (screen.x.round() as i32, screen.y.round() as i32))
        });
        marks.projected_polyline(&points, color);
    }
}

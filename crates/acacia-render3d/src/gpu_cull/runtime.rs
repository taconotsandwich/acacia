use acacia_ecs::{GlobalTransform3D, IncludeInactive, World};
use glam::Mat4;

use crate::camera3d::{Camera3D, Frustum};

pub(super) fn active_camera_frustum(world: &World) -> (Frustum, Mat4) {
    let mut selected: Option<(i32, Frustum, Mat4)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), IncludeInactive, ()>(
        |(_, (camera, transform))| {
            if !camera.enabled {
                return;
            }
            if selected
                .as_ref()
                .is_some_and(|(priority, _, _)| *priority >= camera.priority)
            {
                return;
            }
            let view_proj = camera.projection_matrix() * camera.view_matrix(transform);
            selected = Some((camera.priority, camera.frustum(transform), view_proj));
        },
    );

    selected
        .map(|(_, frustum, view_proj)| (frustum, view_proj))
        .unwrap_or_else(|| (Frustum::from_view_proj(Mat4::IDENTITY), Mat4::IDENTITY))
}

pub(super) fn hiz_mip_count_from_buffer(vp_width: u32, vp_height: u32, byte_size: u64) -> u32 {
    if vp_width == 0 || vp_height == 0 || byte_size == 0 {
        return 0;
    }

    let mut accumulated_bytes = 0;
    let mut levels = 0;
    loop {
        let width = u64::from((vp_width >> levels).max(1));
        let height = u64::from((vp_height >> levels).max(1));
        accumulated_bytes += width * height * 4;
        levels += 1;
        if accumulated_bytes >= byte_size || (width == 1 && height == 1) {
            return levels;
        }
    }
}

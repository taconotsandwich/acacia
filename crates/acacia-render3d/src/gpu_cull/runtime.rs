use acacia_ecs::World;
use glam::Mat4;

use crate::camera3d::Frustum;
use crate::camera_selection3d::render_camera3d;

pub(super) fn active_camera_frustum(world: &World) -> (Frustum, Mat4) {
    render_camera3d(world)
        .map(|(_, camera, transform)| {
            let view_proj = camera.projection_matrix() * camera.view_matrix(&transform);
            (camera.frustum(&transform), view_proj)
        })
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

use acacia_ecs::{Entity, Resource};
use glam::{Mat4, Vec2, Vec3};

use crate::{CurrentRenderZones, EnvironmentEffects};

/// The immutable world-space receiver information retained before frame passes.
/// Scene probe faces keep their actual query; capture never substitutes an origin.
#[derive(Clone, Copy, Debug)]
pub struct PlannedRenderView {
    pub camera_entity: Option<Entity>,
    pub inverse_view_projection: Mat4,
    /// Maximum clip-space jitter: half a render pixel on each axis.
    pub clip_margin: Vec2,
    pub zones: Option<CurrentRenderZones>,
    pub environment_effects: EnvironmentEffects,
    pub capture: bool,
}

impl PlannedRenderView {
    pub fn corners(&self) -> [Vec3; 8] {
        frustum_corners_world(self.inverse_view_projection, 0.0, 1.0, self.clip_margin)
    }
}

/// One admitted frame's actual 3D output receivers, including retained fallback
/// uploads and the scene probe faces that its one capture plan will attempt.
#[derive(Default)]
pub struct FrameRenderViews(pub Vec<PlannedRenderView>);

impl Resource for FrameRenderViews {}

/// Unproject one clip-space box, shared by shadow fitting and frame receivers.
pub fn frustum_corners_world(inverse: Mat4, near_ndc: f32, far_ndc: f32, margin: Vec2) -> [Vec3; 8] {
    let extent = Vec2::ONE + margin;
    [
        Vec3::new(-extent.x, -extent.y, near_ndc),
        Vec3::new(extent.x, -extent.y, near_ndc),
        Vec3::new(-extent.x, extent.y, near_ndc),
        Vec3::new(extent.x, extent.y, near_ndc),
        Vec3::new(-extent.x, -extent.y, far_ndc),
        Vec3::new(extent.x, -extent.y, far_ndc),
        Vec3::new(-extent.x, extent.y, far_ndc),
        Vec3::new(extent.x, extent.y, far_ndc),
    ]
    .map(|corner| inverse.project_point3(corner))
}

/// Twelve corner-index pairs forming the wireframe edges of an 8-corner box.
pub const WIRE_BOX_EDGES: [(usize, usize); 12] = [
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

/// Compute the eight corners of an axis-aligned box ordered for [`WIRE_BOX_EDGES`].
pub fn aabb_corners(min: [f32; 3], max: [f32; 3]) -> [[f32; 3]; 8] {
    [
        [min[0], min[1], min[2]],
        [max[0], min[1], min[2]],
        [max[0], max[1], min[2]],
        [min[0], max[1], min[2]],
        [min[0], min[1], max[2]],
        [max[0], min[1], max[2]],
        [max[0], max[1], max[2]],
        [min[0], max[1], max[2]],
    ]
}

/// Dimensions of HiZ pyramid mip `level` (`max(base >> level, 1)`).
pub fn hiz_mip_dims(width: u32, height: u32, level: u32) -> (u32, u32) {
    ((width >> level).max(1), (height >> level).max(1))
}

/// Count how many full HiZ mip levels fit within a flattened `R32Float` buffer of `byte_size`.
pub fn hiz_mip_count_from_bytes(width: u32, height: u32, byte_size: u64) -> u32 {
    if width == 0 || height == 0 || byte_size == 0 {
        return 0;
    }
    let mut accumulated_bytes = 0u64;
    let mut levels = 0u32;
    loop {
        let (w, h) = hiz_mip_dims(width, height, levels);
        accumulated_bytes += u64::from(w) * u64::from(h) * 4;
        levels += 1;
        if accumulated_bytes >= byte_size || (w == 1 && h == 1) {
            return levels;
        }
    }
}

#[cfg(test)]
#[path = "tests/frame_views.rs"]
mod tests;

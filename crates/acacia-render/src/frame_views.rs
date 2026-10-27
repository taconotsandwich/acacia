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
pub fn frustum_corners_world(
    inverse: Mat4,
    near_ndc: f32,
    far_ndc: f32,
    margin: Vec2,
) -> [Vec3; 8] {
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

#[cfg(test)]
#[path = "tests/frame_views.rs"]
mod tests;

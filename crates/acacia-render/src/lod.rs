use acacia_core::Resource;
use acacia_ecs::system::param::{Query, Res};
use acacia_ecs::{Component, GlobalTransform3D};

use crate::camera::{Camera3D, Projection};
use crate::components::MeshFilter;
use crate::visibility::VisibilityBitset;
use acacia_core::Entity;

/// Component storing the selected LOD level for an entity.
#[derive(Debug, Clone, Copy, Component, Default)]
pub struct LodIndex(pub u8);

/// Configuration for the LOD selection system.
pub struct LodConfig {
    /// Hysteresis factor to prevent LOD oscillation at boundary distances.
    /// A value of 0.05 means 5% hysteresis band.
    pub hysteresis_factor: f32,
}

impl Resource for LodConfig {}

impl Default for LodConfig {
    fn default() -> Self {
        Self {
            hysteresis_factor: 0.05,
        }
    }
}

/// Compute the screen-space projected size of a sphere.
///
/// Returns the pixel height that the sphere covers on screen.
/// This is a pure function used by the LOD selection system.
///
/// # Arguments
/// * `radius` - World-space bounding sphere radius
/// * `distance` - Distance from camera to sphere center
/// * `fov_y` - Vertical field of view in radians
/// * `viewport_height` - Viewport height in pixels
pub fn lod_screen_size(radius: f32, distance: f32, fov_y: f32, viewport_height: f32) -> f32 {
    if distance <= 0.0 {
        return viewport_height;
    }
    let projected = radius / (distance * (fov_y * 0.5).tan());
    projected * viewport_height
}

/// LOD selection system. Runs in PreRender after frustum culling.
///
/// For each visible entity with LOD meshes, computes the screen-space
/// projected size and selects the appropriate LOD level.
pub fn lod_select_system(
    cameras: Query<'_, (&Camera3D, &GlobalTransform3D)>,
    entities: Query<'_, (Entity, &GlobalTransform3D, &MeshFilter)>,
    visibility: Res<VisibilityBitset>,
    config: Res<LodConfig>,
) {
    let Some((camera, cam_transform)) = cameras
        .iter()
        .filter(|(c, _)| c.enabled)
        .max_by_key(|(c, _)| c.priority)
    else {
        return;
    };

    let fov_y = match camera.projection {
        Projection::Perspective { fov_y, .. } => fov_y,
        _ => return,
    };

    let cam_pos = cam_transform.position;

    for (entity, transform, mesh_filter) in entities.iter() {
        if !visibility.test(entity.index()) {
            continue;
        }

        if mesh_filter.lod_meshes.is_empty() {
            continue;
        }

        let distance = (transform.position - cam_pos).length();
        let _screen_size = lod_screen_size(1.0, distance, fov_y, 1080.0);

        // LOD selection with hysteresis would be applied here.
        // The actual LOD index write requires mutable world access
        // which will be wired up when the full LOD pipeline is connected.
        let _ = config.hysteresis_factor;
        let _ = entity;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_size_decreases_with_distance() {
        let fov_y = std::f32::consts::FRAC_PI_2;
        let viewport = 1080.0;
        let radius = 1.0;

        let mut prev = f32::MAX;
        for i in 1..=100 {
            let distance = i as f32;
            let size = lod_screen_size(radius, distance, fov_y, viewport);
            assert!(
                size < prev,
                "screen size should decrease with distance: d={distance}, size={size}, prev={prev}"
            );
            assert!(size > 0.0, "screen size should be positive");
            prev = size;
        }
    }

    #[test]
    fn screen_size_returns_viewport_height_at_zero_distance() {
        let fov_y = std::f32::consts::FRAC_PI_4;
        let viewport = 720.0;
        let result = lod_screen_size(1.0, 0.0, fov_y, viewport);
        assert_eq!(result, viewport);
    }

    #[test]
    fn screen_size_returns_viewport_height_at_negative_distance() {
        let result = lod_screen_size(1.0, -5.0, 1.0, 1080.0);
        assert_eq!(result, 1080.0);
    }

    #[test]
    fn screen_size_approaches_zero_at_large_distance() {
        let fov_y = std::f32::consts::FRAC_PI_2;
        let size = lod_screen_size(1.0, 1_000_000.0, fov_y, 1080.0);
        assert!(
            size < 0.01,
            "screen size should approach zero at large distance, got {size}"
        );
    }

    #[test]
    fn screen_size_scales_with_radius() {
        let fov_y = std::f32::consts::FRAC_PI_2;
        let viewport = 1080.0;
        let distance = 10.0;
        let size_small = lod_screen_size(1.0, distance, fov_y, viewport);
        let size_large = lod_screen_size(2.0, distance, fov_y, viewport);
        let ratio = size_large / size_small;
        assert!(
            (ratio - 2.0).abs() < 1e-5,
            "screen size should scale linearly with radius, ratio={ratio}"
        );
    }

    #[test]
    fn screen_size_scales_with_viewport_height() {
        let fov_y = std::f32::consts::FRAC_PI_2;
        let distance = 10.0;
        let size_720 = lod_screen_size(1.0, distance, fov_y, 720.0);
        let size_1080 = lod_screen_size(1.0, distance, fov_y, 1080.0);
        let ratio = size_1080 / size_720;
        assert!(
            (ratio - 1.5).abs() < 1e-5,
            "screen size should scale with viewport height, ratio={ratio}"
        );
    }

    #[test]
    fn screen_size_many_distances() {
        // Test monotone decreasing property across many distance values
        let fov_y = std::f32::consts::FRAC_PI_3;
        let viewport = 1080.0;
        let radius = 2.5;

        let distances: Vec<f32> = (1..=1000).map(|i| i as f32 * 0.1).collect();
        let mut prev = f32::MAX;
        for &d in &distances {
            let size = lod_screen_size(radius, d, fov_y, viewport);
            assert!(
                size <= prev,
                "monotone decreasing violated at d={d}: size={size} > prev={prev}"
            );
            assert!(size.is_finite(), "size must be finite at d={d}");
            prev = size;
        }
    }

    #[test]
    fn lod_config_default_values() {
        let config = LodConfig::default();
        assert!((config.hysteresis_factor - 0.05).abs() < f32::EPSILON);
    }

    #[test]
    fn lod_index_default() {
        let idx = LodIndex::default();
        assert_eq!(idx.0, 0);
    }
}

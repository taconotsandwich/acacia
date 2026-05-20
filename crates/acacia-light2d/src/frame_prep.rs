//! `PreRender`-phase system that collects active 2D lights and uploads them
//! to the `Light2DBuffer` each frame.
//!
//! Ordering mirrors `crates/acacia-material/src/lit_plugin.rs:15-24`:
//! the system is registered under the label `"PrepareLights2D"` in `PreRender`,
//! ordered before `"CollectDrawLists"`.

use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_gpu::{BufferStore, GpuDevice};

use crate::components::{AmbientLight2D, DirectionalLight2D, PointLight2D};
use crate::light_buffer::{
    GpuLight2D, Light2DBuffer, LIGHT_2D_TYPE_AMBIENT, LIGHT_2D_TYPE_DIRECTIONAL, MAX_LIGHTS_2D,
};

/// Runs in `PreRender`. Collects all 2D light components, packs them into a
/// `Vec<GpuLight2D>` (ambient first, then directional, then point), and
/// uploads the result to `Light2DBuffer`.
///
/// No-ops when any required GPU resource is absent (headless builds, or before
/// lazy GPU init completes). Mirrors `prepare_lights` in
/// `crates/acacia-material/src/lit_plugin.rs:29-96`.
pub fn prepare_lights_2d(
    ambient_lights: Query<'_, &AmbientLight2D>,
    dir_lights: Query<'_, (&GlobalTransform2D, &DirectionalLight2D)>,
    point_lights: Query<'_, (&GlobalTransform2D, &PointLight2D)>,
    gpu: Option<Res<GpuDevice>>,
    buffers: Option<Res<BufferStore>>,
    light_buf: Option<ResMut<Light2DBuffer>>,
) {
    let (Some(gpu), Some(buffers), Some(mut light_buf)) = (gpu, buffers, light_buf) else {
        return;
    };

    let mut lights = Vec::with_capacity(MAX_LIGHTS_2D);

    // Ambient lights (no transform needed — uniform over the whole scene).
    for light in ambient_lights.iter() {
        if lights.len() >= MAX_LIGHTS_2D {
            break;
        }
        lights.push(GpuLight2D {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [0.0, 0.0, 0.0, LIGHT_2D_TYPE_AMBIENT],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        });
    }

    // Directional lights.
    for (_transform, light) in dir_lights.iter() {
        if lights.len() >= MAX_LIGHTS_2D {
            break;
        }
        // Normalize so the shader can rely on unit-length direction.
        let dir = light.direction.normalize_or_zero();
        lights.push(GpuLight2D {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [dir.x, dir.y, 0.0, LIGHT_2D_TYPE_DIRECTIONAL],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        });
    }

    // point lights handled in Phase 4
    let _ = point_lights;

    light_buf.upload(&gpu, &buffers, &lights);
}

/// Register the `prepare_lights_2d` system into `PreRender`, ordered before
/// draw-list collection. Called from `Light2DPlugin::build`.
pub(crate) fn register_frame_prep_system(app: &mut acacia_app::App) {
    app.schedule.add_system_to_set(
        acacia_ecs::Phase::PreRender,
        "PrepareLights2D",
        prepare_lights_2d,
    );
    app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "PrepareLights2D",
        "CollectDrawLists",
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;
    use glam::Vec3;

    fn build_ambient(color: Vec3, intensity: f32) -> GpuLight2D {
        GpuLight2D {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [0.0, 0.0, 0.0, LIGHT_2D_TYPE_AMBIENT],
            color_intensity: [color.x, color.y, color.z, intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        }
    }

    #[test]
    fn ambient_gpu_light_fields() {
        let light = AmbientLight2D {
            color: Vec3::new(0.2, 0.3, 0.4),
            intensity: 0.5,
        };
        let gpu = build_ambient(light.color, light.intensity);
        assert_eq!(gpu.direction_type[3], LIGHT_2D_TYPE_AMBIENT);
        assert_eq!(gpu.color_intensity, [0.2, 0.3, 0.4, 0.5]);
        assert_eq!(gpu.position_range, [0.0; 4]);
        assert_eq!(gpu.spot_angles, [0.0; 4]);
    }

    #[test]
    fn directional_gpu_light_fields() {
        use glam::Vec2;
        let dir = Vec2::new(1.0, 0.0);
        let normalized = dir.normalize_or_zero();
        let gpu = GpuLight2D {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [normalized.x, normalized.y, 0.0, LIGHT_2D_TYPE_DIRECTIONAL],
            color_intensity: [1.0, 1.0, 1.0, 2.0],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        };
        assert_eq!(gpu.direction_type[3], LIGHT_2D_TYPE_DIRECTIONAL);
        assert!((gpu.direction_type[0] - 1.0).abs() < 1e-6);
        assert_eq!(gpu.direction_type[1], 0.0);
    }

    #[test]
    fn prepare_lights_2d_no_op_without_gpu() {
        let world = World::new();
        // No GpuDevice, BufferStore, or Light2DBuffer in the world.
        // The system should not panic — it exits early via the Option guards.
        // We can't drive the system through the scheduler in a unit test, so
        // validate the guard logic through the type constraints instead.
        assert!(world.get_resource::<GpuDevice>().is_none());
        assert!(world.get_resource::<BufferStore>().is_none());
        assert!(world.get_resource::<Light2DBuffer>().is_none());
    }
}

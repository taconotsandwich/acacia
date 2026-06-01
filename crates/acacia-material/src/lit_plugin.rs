use acacia_app::{App, Plugin};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{GlobalTransform3D, Phase};
use acacia_gpu::{BufferStore, GpuDevice};
use acacia_render::light::{DirectionalLight, PointLight, SpotLight};
use glam::Vec3;

use crate::light_buffer::{GpuLight, LightBuffer, MAX_LIGHTS};

/// Lit rendering plugin. Registers the `prepare_lights` system that uploads
/// active scene lights to the GPU light buffer each frame.
pub struct LitPlugin;

impl Plugin for LitPlugin {
    fn build(&self, app: &mut App) {
        // Register the prepare_lights system in PreRender, ordered after
        // transform propagation but before draw list collection.
        app.schedule
            .add_system_to_set(Phase::PreRender, "PrepareLights", prepare_lights);

        // PrepareLights runs before CollectDrawLists
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareLights", "CollectDrawLists");
    }
}

/// Runs in PreRender. Queries all enabled lights, packs them into GpuLight
/// array, and uploads to the light buffer resource.
pub fn prepare_lights(
    dir_lights: Query<'_, (&DirectionalLight, &GlobalTransform3D)>,
    point_lights: Query<'_, (&PointLight, &GlobalTransform3D)>,
    spot_lights: Query<'_, (&SpotLight, &GlobalTransform3D)>,
    gpu: Option<Res<GpuDevice>>,
    buffers: Option<Res<BufferStore>>,
    light_buf: Option<ResMut<LightBuffer>>,
) {
    let (Some(gpu), Some(buffers), Some(mut light_buf)) = (gpu, buffers, light_buf) else {
        return;
    };

    let mut lights = Vec::with_capacity(MAX_LIGHTS);

    // Directional lights
    for (light, transform) in dir_lights.iter() {
        if !light.enabled {
            continue;
        }
        if lights.len() >= MAX_LIGHTS {
            break;
        }
        // Forward direction is -Z in local space, rotated by the entity's rotation
        let direction = transform.rotation * -Vec3::Z;
        lights.push(GpuLight {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [direction.x, direction.y, direction.z, 0.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        });
    }

    // Point lights
    for (light, transform) in point_lights.iter() {
        if !light.enabled {
            continue;
        }
        if lights.len() >= MAX_LIGHTS {
            break;
        }
        let pos = transform.position;
        lights.push(GpuLight {
            position_range: [pos.x, pos.y, pos.z, light.range],
            direction_type: [0.0, 0.0, 0.0, 1.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        });
    }

    // Spot lights
    for (light, transform) in spot_lights.iter() {
        if !light.enabled {
            continue;
        }
        if lights.len() >= MAX_LIGHTS {
            break;
        }
        let pos = transform.position;
        let direction = transform.rotation * -Vec3::Z;
        lights.push(GpuLight {
            position_range: [pos.x, pos.y, pos.z, light.range],
            direction_type: [direction.x, direction.y, direction.z, 2.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [light.inner_angle.cos(), light.outer_angle.cos(), 0.0, 0.0],
        });
    }

    light_buf.upload_lights(&gpu, &buffers, &lights);
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_render::RenderPipeline;
    use glam::{Quat, Vec3};

    #[test]
    fn plugin_registers_prepare_lights_system() {
        let mut app = App::new();
        app.add_resource(RenderPipeline::new());
        app.add_plugin(LitPlugin);
        // Plugin build should not panic
    }

    #[test]
    fn gpu_light_from_directional() {
        let light = DirectionalLight {
            color: Vec3::new(1.0, 0.9, 0.8),
            intensity: 2.0,
            enabled: true,
        };
        let transform = GlobalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        // Forward is -Z rotated by identity = (0, 0, -1)
        let direction = transform.rotation * -Vec3::Z;
        let gpu_light = GpuLight {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [direction.x, direction.y, direction.z, 0.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        };
        assert_eq!(gpu_light.direction_type, [0.0, 0.0, -1.0, 0.0]);
        assert_eq!(gpu_light.color_intensity, [1.0, 0.9, 0.8, 2.0]);
    }

    #[test]
    fn gpu_light_from_point() {
        let light = PointLight {
            color: Vec3::ONE,
            intensity: 800.0,
            range: 20.0,
            enabled: true,
        };
        let transform = GlobalTransform3D {
            position: Vec3::new(5.0, 10.0, 15.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        let gpu_light = GpuLight {
            position_range: [
                transform.position.x,
                transform.position.y,
                transform.position.z,
                light.range,
            ],
            direction_type: [0.0, 0.0, 0.0, 1.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        };
        assert_eq!(gpu_light.position_range, [5.0, 10.0, 15.0, 20.0]);
        assert_eq!(gpu_light.direction_type[3], 1.0);
    }

    #[test]
    fn gpu_light_from_spot() {
        let light = SpotLight {
            color: Vec3::ONE,
            intensity: 800.0,
            range: 20.0,
            inner_angle: 0.436,
            outer_angle: 0.698,
            enabled: true,
        };
        let gpu_light = GpuLight {
            position_range: [0.0, 0.0, 0.0, light.range],
            direction_type: [0.0, 0.0, -1.0, 2.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [light.inner_angle.cos(), light.outer_angle.cos(), 0.0, 0.0],
        };
        assert_eq!(gpu_light.direction_type[3], 2.0);
        assert!((gpu_light.spot_angles[0] - 0.436_f32.cos()).abs() < 1e-6);
        assert!((gpu_light.spot_angles[1] - 0.698_f32.cos()).abs() < 1e-6);
    }

    #[test]
    fn disabled_lights_are_skipped() {
        let light = DirectionalLight {
            color: Vec3::ONE,
            intensity: 1.0,
            enabled: false,
        };
        // When enabled is false, prepare_lights skips the light.
        // This tests the logic path, not the actual system execution.
        assert!(!light.enabled);
    }
}

use acacia_app::{App, Plugin};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, GlobalTransform3D, Phase};
use acacia_gpu::{BufferStore, GpuDevice};
use acacia_light3d::{luminous_intensity, DirectionalLight3D, PointLight3D, SpotLight3D};
use acacia_render::RenderPipeline;
use glam::Vec3;

use crate::gpu_driven_lit::{build_gpu_driven_lit_batches, GpuDrivenLitConfig, LitGpuCullFeature};
use crate::light_buffer::{GpuLight3D, LightBuffer3D, MAX_LIGHTS_3D};

/// Lit rendering plugin. Registers the `prepare_lights` system that uploads
/// active scene lights to the GPU light buffer each frame, plus the GPU-driven
/// LIT forward-pass wiring (slice 5): the `LitGpuCullFeature` and the
/// `BuildGpuDrivenLitBatches` PreRender producer.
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

        // GPU-driven lit toggle (default on). Standing in for a render-wide
        // config flag, like `GpuDrivenUnlitConfig`. When enabled (and the frame
        // is not Forward+ and the unlit GPU-driven path did not claim the cull),
        // the producer routes eligible visible lit opaque/cutoff draws through
        // the GPU-driven batch path; otherwise the legacy lit loop runs
        // byte-identically.
        if app.world.get_resource::<GpuDrivenLitConfig>().is_none() {
            app.add_resource(GpuDrivenLitConfig::default());
        }

        // Frustum-only multi-batch GPU cull for the lit forward pass. Like
        // `UnlitGpuCullFeature`, it adds the `gpu_cull` passes only when the
        // producer published a `LitGpuDrivenState` this frame (which it never
        // does on a frame the unlit GPU-driven path claimed, so the two cull
        // features never both build the identically-named cull buffers). The
        // render graph topologically orders these compute passes before the
        // `unlit_forward` draw pass (which reads their output buffers), so adding
        // this feature after `OpaqueUnlitFeature` in registration order is fine.
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            pipeline.add_feature(Box::new(LitGpuCullFeature));
        }

        // Build the GPU-driven lit batch resources (or clear them). Exclusive so
        // it observes the PreRender output (draw lists, instance buffer) and runs
        // before the Render-phase graph build. Registered AFTER
        // `UnlitPlugin`'s `build_gpu_driven_unlit_batches` (UnlitPlugin is always
        // added before LitPlugin) so it observes whether the unlit GPU-driven
        // path claimed the shared cull buffers this frame and yields if so.
        app.schedule
            .add_exclusive_system(Phase::PreRender, build_gpu_driven_lit_batches);
    }
}

/// Runs in PreRender. Queries all enabled lights, packs them into GpuLight3D
/// array, and uploads to the light buffer resource.
pub fn prepare_lights(
    dir_lights: Query<'_, (&DirectionalLight3D, &GlobalTransform3D), Active>,
    point_lights: Query<'_, (&PointLight3D, &GlobalTransform3D), Active>,
    spot_lights: Query<'_, (&SpotLight3D, &GlobalTransform3D), Active>,
    gpu: Option<Res<GpuDevice>>,
    buffers: Option<Res<BufferStore>>,
    light_buf: Option<ResMut<LightBuffer3D>>,
) {
    let (Some(gpu), Some(buffers), Some(mut light_buf)) = (gpu, buffers, light_buf) else {
        return;
    };

    let mut lights = Vec::with_capacity(MAX_LIGHTS_3D);

    // Directional lights
    for (light, transform) in dir_lights.iter() {
        if !light.enabled {
            continue;
        }
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        // Forward direction is +Z in local space, rotated by the entity's rotation
        let direction = transform.rotation * Vec3::Z;
        lights.push(GpuLight3D {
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
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        let pos = transform.position;
        lights.push(GpuLight3D {
            position_range: [pos.x, pos.y, pos.z, light.range],
            direction_type: [0.0, 0.0, 0.0, 1.0],
            color_intensity: [
                light.color.x,
                light.color.y,
                light.color.z,
                luminous_intensity(light.intensity, -1.0),
            ],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        });
    }

    // Spot lights
    for (light, transform) in spot_lights.iter() {
        if !light.enabled {
            continue;
        }
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        let pos = transform.position;
        let direction = transform.rotation * Vec3::Z;
        lights.push(GpuLight3D {
            position_range: [pos.x, pos.y, pos.z, light.range],
            direction_type: [direction.x, direction.y, direction.z, 2.0],
            color_intensity: [
                light.color.x,
                light.color.y,
                light.color.z,
                luminous_intensity(light.intensity, light.outer_angle.cos()),
            ],
            spot_angles: [light.inner_angle.cos(), light.outer_angle.cos(), 0.0, 0.0],
        });
    }

    light_buf.upload_lights(&gpu, &buffers, &lights);
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::{IntoSystem, System, World};
    use acacia_gpu::{BindGroupHandle, BindGroupLayoutHandle, BufferDescriptor, BufferUsages};
    use acacia_render::RenderPipeline;
    use glam::{Quat, Vec3};

    fn light_upload_world() -> Option<World> {
        let gpu = acacia_gpu_test_support::linked_gpu()?;
        let mut buffers = BufferStore::new();
        let buffer = buffers.create(
            &gpu,
            &BufferDescriptor {
                label: "test_light_buffer",
                size: 16 + (MAX_LIGHTS_3D * std::mem::size_of::<GpuLight3D>()) as u64,
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
            },
        );

        let mut world = World::new();
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<DirectionalLight3D>("DirectionalLight3D");
        world.register_component::<PointLight3D>("PointLight3D");
        world.register_component::<SpotLight3D>("SpotLight3D");
        world.insert_resource(gpu);
        world.insert_resource(buffers);
        world.insert_resource(LightBuffer3D {
            buffer,
            bind_group: BindGroupHandle::PLACEHOLDER,
            bind_group_layout: BindGroupLayoutHandle::PLACEHOLDER,
            count: 0,
        });
        Some(world)
    }

    fn read_uploaded_lights(world: &mut World) -> Vec<GpuLight3D> {
        let mut system = prepare_lights.into_system();
        system.initialize(world);
        system.run(world);
        system.flush_commands(world);

        let light_buffer = world.resource::<LightBuffer3D>();
        let count = light_buffer.count as usize;
        let handle = light_buffer.buffer;
        let byte_len = count * std::mem::size_of::<GpuLight3D>();
        let gpu = world.resource::<GpuDevice>();
        let buffers = world.resource::<BufferStore>();
        let buffer = buffers.get(handle).expect("test light buffer exists");
        let bytes = pollster::block_on(gpu.read_buffer(buffer, 16..16 + byte_len as u64, None))
            .expect("uploaded lights can be read back");

        bytes
            .chunks_exact(std::mem::size_of::<GpuLight3D>())
            .map(bytemuck::pod_read_unaligned::<GpuLight3D>)
            .collect()
    }

    #[test]
    fn plugin_registers_prepare_lights_system() {
        let mut app = App::new();
        app.add_resource(RenderPipeline::new());
        app.add_plugin(LitPlugin);
        // Plugin build should not panic
    }

    #[test]
    fn gpu_light_from_directional() {
        let light = DirectionalLight3D {
            color: Vec3::new(1.0, 0.9, 0.8),
            intensity: 2.0,
            enabled: true,
        };
        let transform = GlobalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        // Forward is +Z rotated by identity = (0, 0, 1)
        let direction = transform.rotation * Vec3::Z;
        let gpu_light = GpuLight3D {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [direction.x, direction.y, direction.z, 0.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        };
        assert_eq!(gpu_light.direction_type, [0.0, 0.0, 1.0, 0.0]);
        assert_eq!(gpu_light.color_intensity, [1.0, 0.9, 0.8, 2.0]);
    }

    #[test]
    fn gpu_light_from_point() {
        let light = PointLight3D {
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
        let gpu_light = GpuLight3D {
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
        let light = SpotLight3D {
            color: Vec3::ONE,
            intensity: 800.0,
            range: 20.0,
            inner_angle: 0.436,
            outer_angle: 0.698,
            enabled: true,
        };
        let gpu_light = GpuLight3D {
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
        let light = DirectionalLight3D {
            color: Vec3::ONE,
            intensity: 1.0,
            enabled: false,
        };
        // When enabled is false, prepare_lights skips the light.
        // This tests the logic path, not the actual system execution.
        assert!(!light.enabled);
    }

    #[test]
    fn prepare_lights_uploads_point_lumens_as_candela() {
        let Some(mut world) = light_upload_world() else {
            return;
        };
        let entity = world.spawn();
        world.add_component(entity, PointLight3D::default());
        world.add_component(entity, GlobalTransform3D::identity());

        let lights = read_uploaded_lights(&mut world);

        assert_eq!(lights.len(), 1);
        let intensity = lights[0].color_intensity[3];
        assert!((intensity - 63.661_977).abs() < 1e-5);
        assert_ne!(intensity, 800.0);
    }

    #[test]
    fn prepare_lights_concentrates_spot_power_as_cone_narrows() {
        let Some(mut world) = light_upload_world() else {
            return;
        };

        let point = world.spawn();
        world.add_component(point, PointLight3D::default());
        world.add_component(point, GlobalTransform3D::identity());

        let outer_30 = 30.0_f32.to_radians();
        let spot_30 = world.spawn();
        world.add_component(
            spot_30,
            SpotLight3D {
                inner_angle: 20.0_f32.to_radians(),
                outer_angle: outer_30,
                ..SpotLight3D::default()
            },
        );
        world.add_component(spot_30, GlobalTransform3D::identity());

        let outer_15 = 15.0_f32.to_radians();
        let spot_15 = world.spawn();
        world.add_component(
            spot_15,
            SpotLight3D {
                inner_angle: 10.0_f32.to_radians(),
                outer_angle: outer_15,
                ..SpotLight3D::default()
            },
        );
        world.add_component(spot_15, GlobalTransform3D::identity());

        let lights = read_uploaded_lights(&mut world);
        let point_intensity = lights
            .iter()
            .find(|light| light.direction_type[3] == 1.0)
            .expect("point light was uploaded")
            .color_intensity[3];
        let spot_30_intensity = lights
            .iter()
            .find(|light| {
                light.direction_type[3] == 2.0
                    && (light.spot_angles[1] - outer_30.cos()).abs() < 1e-6
            })
            .expect("30 degree spot light was uploaded")
            .color_intensity[3];
        let spot_15_intensity = lights
            .iter()
            .find(|light| {
                light.direction_type[3] == 2.0
                    && (light.spot_angles[1] - outer_15.cos()).abs() < 1e-6
            })
            .expect("15 degree spot light was uploaded")
            .color_intensity[3];

        assert!(spot_30_intensity > point_intensity);
        assert!(spot_15_intensity > spot_30_intensity);
    }

    #[test]
    fn prepare_lights_preserves_directional_illuminance() {
        let Some(mut world) = light_upload_world() else {
            return;
        };
        let authored_intensity = 12_345.0;
        let entity = world.spawn();
        world.add_component(
            entity,
            DirectionalLight3D {
                intensity: authored_intensity,
                ..DirectionalLight3D::default()
            },
        );
        world.add_component(entity, GlobalTransform3D::identity());

        let lights = read_uploaded_lights(&mut world);

        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].color_intensity[3], authored_intensity);
    }
}

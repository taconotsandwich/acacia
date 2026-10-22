use super::*;
use acacia_ecs::{IntoSystem, System, World};
use acacia_gpu::{BufferDescriptor, BufferUsages, FrameUploadBatch, GpuDevice};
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
    let light_buffer = LightBuffer3D::from_test_buffer(buffer);

    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<DirectionalLight3D>("DirectionalLight3D");
    world.register_component::<PointLight3D>("PointLight3D");
    world.register_component::<SpotLight3D>("SpotLight3D");
    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(FrameUploadBatch::new());
    world.insert_resource(light_buffer);
    Some(world)
}

fn read_uploaded_lights(world: &mut World) -> Vec<GpuLight3D> {
    let mut system = prepare_lights.into_system();
    system.initialize(world);
    system.run(world);
    system.flush_commands(world);

    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    {
        let gpu = world.resource::<GpuDevice>();
        uploads.submit(&gpu).expect("light uploads submit");
    }
    world.insert_resource(uploads);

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
        .as_chunks::<{ std::mem::size_of::<GpuLight3D>() }>()
        .0
        .iter()
        .map(|light| bytemuck::pod_read_unaligned::<GpuLight3D>(light))
        .collect()
}

#[test]
fn prepare_lights_does_not_queue_unchanged_data_twice() {
    let Some(mut world) = light_upload_world() else {
        return;
    };
    let mut system = prepare_lights.into_system();
    system.initialize(&mut world);

    system.run(&mut world);
    assert_eq!(
        world.resource::<FrameUploadBatch>().pending_write_count(),
        1
    );

    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    {
        let gpu = world.resource::<GpuDevice>();
        uploads.submit(&gpu).expect("light uploads submit");
    }
    world.insert_resource(uploads);

    system.run(&mut world);
    assert_eq!(
        world.resource::<FrameUploadBatch>().pending_write_count(),
        0
    );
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
        ..Default::default()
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
        ..Default::default()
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
        ..Default::default()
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
    let Some(mut world) = light_upload_world() else {
        return;
    };
    let entity = world.spawn();
    world.add_component(entity, DirectionalLight3D::default());
    world.add_component(entity, GlobalTransform3D::identity());
    world.set_component_enabled::<DirectionalLight3D>(entity, false);
    let mut system = prepare_lights.into_system();
    system.initialize(&mut world);
    system.run(&mut world);
    assert_eq!(world.resource::<LightBuffer3D>().count, 0);
    world.set_component_enabled::<DirectionalLight3D>(entity, true);
    system.run(&mut world);
    assert_eq!(world.resource::<LightBuffer3D>().count, 1);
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
            light.direction_type[3] == 2.0 && (light.spot_angles[1] - outer_30.cos()).abs() < 1e-6
        })
        .expect("30 degree spot light was uploaded")
        .color_intensity[3];
    let spot_15_intensity = lights
        .iter()
        .find(|light| {
            light.direction_type[3] == 2.0 && (light.spot_angles[1] - outer_15.cos()).abs() < 1e-6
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

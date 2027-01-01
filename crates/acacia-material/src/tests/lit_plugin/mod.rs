use super::*;
use acacia_core::Vector2;
use acacia_ecs::{IntoSystem, System, World};
use acacia_gpu::{FrameUploadBatch, GpuDevice};
use acacia_light3d::{AtmosphereLight, DiscLight, RectLight};
use acacia_render::AcaciaRenderer;
use acacia_rhi::{BufferDescriptor, BufferUsages};
use glam::{Quat, Vec3};

use crate::light_buffer::{
    LIGHT_FLAG_CASTS_SHADOWS, LIGHT_FLAG_CONTACT_SHADOWS, LIGHT_PARAM_NONE, SHADOW_SLOT_DISABLED,
};

fn light_upload_world() -> Option<World> {
    let gpu = acacia_gpu_test_support::linked_gpu()?;
    let mut buffers = BufferStore::new();
    let buffer = buffers.create(
        &gpu,
        &BufferDescriptor::labeled(
            "test_light_buffer",
            16 + (MAX_LIGHTS_3D * std::mem::size_of::<GpuLight3D>()) as u64,
            BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
        ),
    );
    let light_buffer = LightBuffer3D::from_test_buffer(buffer);

    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<DirectionalLight3D>("DirectionalLight3D");
    world.register_component::<PointLight3D>("PointLight3D");
    world.register_component::<SpotLight3D>("SpotLight3D");
    world.register_component::<RectLight>("RectLight");
    world.register_component::<DiscLight>("DiscLight");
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
    assert_eq!(world.resource::<FrameUploadBatch>().pending_write_count(), 1);

    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    {
        let gpu = world.resource::<GpuDevice>();
        uploads.submit(&gpu).expect("light uploads submit");
    }
    world.insert_resource(uploads);

    system.run(&mut world);
    assert_eq!(world.resource::<FrameUploadBatch>().pending_write_count(), 0);
}

#[test]
fn plugin_registers_prepare_lights_system() {
    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_plugin(LitPlugin);
    // Plugin build should not panic
}

/// Upload one light of every kind, all of `color`, and return the records:
/// directional, point, spot, rect, disc.
fn uploaded_with_color(color: Color) -> Option<Vec<GpuLight3D>> {
    let mut world = light_upload_world()?;
    macro_rules! spawn {
        ($($light:ty),*) => {$(
            let entity = world.spawn();
            world.add_component(entity, <$light>::default().with_color(color).unwrap());
            world.add_component(entity, WorldTransform3D::identity());
        )*};
    }
    spawn!(DirectionalLight3D, PointLight3D, SpotLight3D, RectLight, DiscLight);
    let lights = read_uploaded_lights(&mut world);
    let kinds: Vec<f32> = lights.iter().map(|light| light.direction_type[3]).collect();
    assert_eq!(kinds, [0.0, 1.0, 2.0, 3.0, 4.0]);
    Some(lights)
}

#[test]
fn prepare_lights_uploads_the_linear_light_of_an_srgb_color() {
    let Some(lights) = uploaded_with_color(Color::new(1.0, 0.5, 0.25, 1.0)) else {
        return;
    };
    for light in &lights {
        let kind = light.direction_type[3];
        // The linear light of sRGB 1, 0.5 and 0.25.
        assert_vec_close(
            &light.color_intensity[..3],
            Vec3::new(1.0, 0.214_041_14, 0.050_876_09),
            &format!("light type {kind}"),
        );
    }
    assert_eq!(
        lights[0].color_intensity[3],
        DirectionalLight3D::default().intensity(),
        "an intensity is linear as authored"
    );
    assert_eq!(lights[0].direction_type, [0.0, 0.0, 1.0, 0.0]);
}

#[test]
fn prepare_lights_uploads_white_as_it_is() {
    let Some(lights) = uploaded_with_color(Color::WHITE) else {
        return;
    };
    for light in &lights {
        assert_eq!(
            light.color_intensity[..3],
            [1.0; 3],
            "light type {}",
            light.direction_type[3]
        );
    }
}

#[test]
fn gpu_light_from_point() {
    let light = PointLight3D::default()
        .with_color(Color::WHITE)
        .unwrap()
        .with_intensity(800.0)
        .unwrap()
        .with_range(20.0)
        .unwrap();
    let transform = acacia_ecs::engine::world_transform_3d(Vec3::new(5.0, 10.0, 15.0), Quat::IDENTITY, Vec3::ONE);
    let gpu_light = GpuLight3D {
        position_range: [
            transform.position().x,
            transform.position().y,
            transform.position().z,
            light.range(),
        ],
        direction_type: [0.0, 0.0, 0.0, 1.0],
        color_intensity: [
            light.color().r(),
            light.color().g(),
            light.color().b(),
            light.intensity(),
        ],
        spot_angles: [0.0, 0.0, 0.0, 0.0],
        shape: [0.0; 4],
        params: [0; 4],
        extra: GpuLight3D::DEFAULT_EXTRA,
    };
    assert_eq!(gpu_light.position_range, [5.0, 10.0, 15.0, 20.0]);
    assert_eq!(gpu_light.direction_type[3], 1.0);
}

#[test]
fn gpu_light_from_spot() {
    let light = SpotLight3D::default()
        .with_color(Color::WHITE)
        .unwrap()
        .with_intensity(800.0)
        .unwrap()
        .with_range(20.0)
        .unwrap()
        .with_inner_angle(0.436)
        .unwrap()
        .with_outer_angle(0.698)
        .unwrap();
    let gpu_light = GpuLight3D {
        position_range: [0.0, 0.0, 0.0, light.range()],
        direction_type: [0.0, 0.0, -1.0, 2.0],
        color_intensity: [
            light.color().r(),
            light.color().g(),
            light.color().b(),
            light.intensity(),
        ],
        spot_angles: [light.inner_angle().cos(), light.outer_angle().cos(), 0.0, 0.0],
        shape: [0.0; 4],
        params: [0; 4],
        extra: GpuLight3D::DEFAULT_EXTRA,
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
    world.add_component(entity, WorldTransform3D::identity());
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
    world.add_component(entity, WorldTransform3D::identity());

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
    world.add_component(point, WorldTransform3D::identity());

    let outer_30 = 30.0_f32.to_radians();
    let spot_30 = world.spawn();
    world.add_component(
        spot_30,
        SpotLight3D::default()
            .with_inner_angle(20.0_f32.to_radians())
            .unwrap()
            .with_outer_angle(outer_30)
            .unwrap(),
    );
    world.add_component(spot_30, WorldTransform3D::identity());

    let outer_15 = 15.0_f32.to_radians();
    let spot_15 = world.spawn();
    world.add_component(
        spot_15,
        SpotLight3D::default()
            .with_inner_angle(10.0_f32.to_radians())
            .unwrap()
            .with_outer_angle(outer_15)
            .unwrap(),
    );
    world.add_component(spot_15, WorldTransform3D::identity());

    let lights = read_uploaded_lights(&mut world);
    let point_intensity = lights
        .iter()
        .find(|light| light.direction_type[3] == 1.0)
        .expect("point light was uploaded")
        .color_intensity[3];
    let spot_30_intensity = lights
        .iter()
        .find(|light| light.direction_type[3] == 2.0 && (light.spot_angles[1] - outer_30.cos()).abs() < 1e-6)
        .expect("30 degree spot light was uploaded")
        .color_intensity[3];
    let spot_15_intensity = lights
        .iter()
        .find(|light| light.direction_type[3] == 2.0 && (light.spot_angles[1] - outer_15.cos()).abs() < 1e-6)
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
        DirectionalLight3D::default()
            .with_intensity(authored_intensity)
            .unwrap(),
    );
    world.add_component(entity, WorldTransform3D::identity());

    let lights = read_uploaded_lights(&mut world);

    assert_eq!(lights.len(), 1);
    assert_eq!(lights[0].color_intensity[3], authored_intensity);
}

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < 1e-5,
        "{what}: expected {expected}, got {actual}"
    );
}

fn assert_vec_close(actual: &[f32], expected: Vec3, what: &str) {
    for (axis, (actual, expected)) in actual.iter().zip(expected.to_array()).enumerate() {
        assert_close(*actual, expected, &format!("{what}[{axis}]"));
    }
}

#[test]
fn prepare_lights_uploads_shadow_and_contact_flags() {
    let Some(mut world) = light_upload_world() else {
        return;
    };
    let sun = world.spawn();
    world.add_component(
        sun,
        DirectionalLight3D::default()
            .with_casts_shadows(false)
            .with_contact_shadows(true),
    );
    world.add_component(sun, WorldTransform3D::identity());
    let point = world.spawn();
    world.add_component(
        point,
        PointLight3D::default()
            .with_casts_shadows(true)
            .with_contact_shadows(false),
    );
    world.add_component(point, WorldTransform3D::identity());
    let spot = world.spawn();
    world.add_component(
        spot,
        SpotLight3D::default()
            .with_casts_shadows(true)
            .with_contact_shadows(true),
    );
    world.add_component(spot, WorldTransform3D::identity());

    let lights = read_uploaded_lights(&mut world);

    assert_eq!(lights.len(), 3);
    assert_eq!(lights[0].params[0], LIGHT_FLAG_CONTACT_SHADOWS);
    assert_eq!(lights[1].params[0], LIGHT_FLAG_CASTS_SHADOWS);
    assert_eq!(
        lights[2].params[0],
        LIGHT_FLAG_CASTS_SHADOWS | LIGHT_FLAG_CONTACT_SHADOWS
    );
    for (light, bit) in lights.iter().zip([0, LIGHT_PARAM_NONE, 1]) {
        assert_eq!(light.params[1], bit);
        assert_eq!(light.params[3], 0, "params[3] is reserved");
        assert_eq!(light.extra[0], crate::light_buffer::LIGHT_LAYER_MASK_ALL);
        assert_eq!(light.extra[1], LIGHT_PARAM_NONE, "no light has a cookie");
        assert_eq!(light.extra[2], LIGHT_PARAM_NONE, "no light has an IES profile");
        assert_eq!(light.extra[3], 1.0_f32.to_bits(), "default volumetric intensity is 1.0");
    }
}

#[test]
fn prepare_lights_uploads_layer_mask_for_all_five_light_kinds() {
    use acacia_app::RenderLayerMask;

    let Some(mut world) = light_upload_world() else {
        return;
    };
    let dir = world.spawn();
    world.add_component(
        dir,
        DirectionalLight3D::default().with_layer_mask(RenderLayerMask::new(0b00001)),
    );
    world.add_component(dir, WorldTransform3D::identity());
    let point = world.spawn();
    world.add_component(
        point,
        PointLight3D::default().with_layer_mask(RenderLayerMask::new(0b00010)),
    );
    world.add_component(point, WorldTransform3D::identity());
    let spot = world.spawn();
    world.add_component(
        spot,
        SpotLight3D::default().with_layer_mask(RenderLayerMask::new(0b00100)),
    );
    world.add_component(spot, WorldTransform3D::identity());
    let rect = world.spawn();
    world.add_component(
        rect,
        RectLight::default().with_layer_mask(RenderLayerMask::new(0b01000)),
    );
    world.add_component(rect, WorldTransform3D::identity());
    let disc = world.spawn();
    world.add_component(
        disc,
        DiscLight::default().with_layer_mask(RenderLayerMask::new(0b10000)),
    );
    world.add_component(disc, WorldTransform3D::identity());

    let lights = read_uploaded_lights(&mut world);
    assert_eq!(lights.len(), 5);
    for (index, expected_mask) in [0b00001, 0b00010, 0b00100, 0b01000, 0b10000].into_iter().enumerate() {
        assert_eq!(lights[index].direction_type[3], index as f32);
        assert_eq!(
            lights[index].extra,
            [expected_mask, LIGHT_PARAM_NONE, LIGHT_PARAM_NONE, 1.0_f32.to_bits()],
            "light kind {index} uploaded wrong extra lane"
        );
    }
}

#[test]
fn prepare_lights_uploads_source_sizes() {
    let Some(mut world) = light_upload_world() else {
        return;
    };
    let sun = world.spawn();
    world.add_component(
        sun,
        DirectionalLight3D::default().with_angular_diameter(0.00925).unwrap(),
    );
    world.add_component(sun, WorldTransform3D::identity());
    let point = world.spawn();
    world.add_component(point, PointLight3D::default().with_source_radius(0.25).unwrap());
    world.add_component(point, WorldTransform3D::identity());
    let spot = world.spawn();
    world.add_component(spot, SpotLight3D::default().with_source_radius(0.1).unwrap());
    world.add_component(spot, WorldTransform3D::identity());

    let lights = read_uploaded_lights(&mut world);

    assert_eq!(lights.len(), 3);
    assert_eq!(&lights[0].shape[..3], &[0.0; 3]);
    assert_close(lights[0].shape[3], 0.00925_f32 * 0.5, "sun angular radius");
    assert_eq!(lights[1].shape, [0.0, 0.0, 0.0, 0.25]);
    assert_eq!(lights[2].shape, [0.0, 0.0, 0.0, 0.1]);
}

#[test]
fn prepare_lights_applies_color_temperature_and_volumetric_intensity() {
    let Some(mut world) = light_upload_world() else {
        return;
    };
    let warm_expected = acacia_light3d::engine::linear_light_color(Color::WHITE, true, 2_000.0);
    let sun_off = world.spawn();
    world.add_component(
        sun_off,
        DirectionalLight3D::default()
            .with_use_color_temperature(false)
            .with_color_temperature(2_000.0)
            .unwrap()
            .with_volumetric_intensity(0.0)
            .unwrap(),
    );
    world.add_component(sun_off, WorldTransform3D::identity());
    let sun_on = world.spawn();
    world.add_component(
        sun_on,
        DirectionalLight3D::default()
            .with_use_color_temperature(true)
            .with_color_temperature(2_000.0)
            .unwrap()
            .with_volumetric_intensity(2.5)
            .unwrap(),
    );
    world.add_component(sun_on, WorldTransform3D::identity());
    let point = world.spawn();
    world.add_component(
        point,
        PointLight3D::default()
            .with_use_color_temperature(true)
            .with_color_temperature(2_000.0)
            .unwrap()
            .with_volumetric_intensity(3.0)
            .unwrap(),
    );
    world.add_component(point, WorldTransform3D::identity());
    let spot = world.spawn();
    world.add_component(
        spot,
        SpotLight3D::default()
            .with_use_color_temperature(true)
            .with_color_temperature(2_000.0)
            .unwrap()
            .with_volumetric_intensity(0.25)
            .unwrap(),
    );
    world.add_component(spot, WorldTransform3D::identity());
    let rect = world.spawn();
    world.add_component(
        rect,
        RectLight::default()
            .with_use_color_temperature(true)
            .with_color_temperature(2_000.0)
            .unwrap(),
    );
    world.add_component(rect, WorldTransform3D::identity());
    let disc = world.spawn();
    world.add_component(
        disc,
        DiscLight::default()
            .with_use_color_temperature(true)
            .with_color_temperature(2_000.0)
            .unwrap(),
    );
    world.add_component(disc, WorldTransform3D::identity());

    let lights = read_uploaded_lights(&mut world);
    assert_eq!(lights.len(), 6);
    assert_vec_close(&lights[0].color_intensity[..3], Vec3::ONE, "disabled color temp");
    assert_eq!(lights[0].extra[3], 0.0_f32.to_bits());
    for (idx, expected_vol) in [(1, 2.5_f32), (2, 3.0), (3, 0.25), (4, 1.0), (5, 1.0)] {
        assert_vec_close(
            &lights[idx].color_intensity[..3],
            warm_expected,
            &format!("light {idx}"),
        );
        assert_eq!(lights[idx].extra[3], expected_vol.to_bits(), "light {idx} vol");
    }
}

#[test]
fn prepare_lights_uploads_atmosphere_roles() {
    let Some(mut world) = light_upload_world() else {
        return;
    };
    let roles = [
        (AtmosphereLight::None, 1.0, 0),
        (AtmosphereLight::Primary, 2.0, 1),
        (AtmosphereLight::Secondary, 3.0, 2),
    ];
    for (role, intensity, _) in roles {
        let light = world.spawn();
        world.add_component(
            light,
            DirectionalLight3D::default()
                .with_atmosphere_light(role)
                .with_intensity(intensity)
                .unwrap(),
        );
        world.add_component(light, WorldTransform3D::identity());
    }
    let point = world.spawn();
    world.add_component(point, PointLight3D::default());
    world.add_component(point, WorldTransform3D::identity());

    let lights = read_uploaded_lights(&mut world);

    assert_eq!(lights.len(), 4);
    for (role, intensity, expected) in roles {
        let light = lights
            .iter()
            .find(|light| light.direction_type[3] == 0.0 && light.color_intensity[3] == intensity)
            .unwrap_or_else(|| panic!("{role:?} directional light was uploaded"));
        assert_eq!(light.params[2], expected, "{role:?}");
    }
    let point = lights
        .iter()
        .find(|light| light.direction_type[3] == 1.0)
        .expect("point light was uploaded");
    assert_eq!(point.params[2], 0, "only directional lights take a role");
}

#[test]
fn prepare_lights_uploads_rect_and_disc_shapes_after_punctual_lights() {
    let Some(mut world) = light_upload_world() else {
        return;
    };
    let rect_rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let rect_light = RectLight::default()
        .with_intensity(1_000.0)
        .unwrap()
        .with_size(Vector2::new(2.0, 1.0))
        .unwrap()
        .with_casts_shadows(false)
        .with_contact_shadows(true);
    let rect = world.spawn();
    world.add_component(rect, rect_light.clone());
    world.add_component(
        rect,
        acacia_ecs::engine::world_transform_3d(Vec3::new(1.0, 2.0, 3.0), rect_rotation, Vec3::ONE),
    );
    let disc_light = DiscLight::default().with_radius(0.25).unwrap();
    let disc = world.spawn();
    world.add_component(disc, disc_light.clone());
    world.add_component(
        disc,
        acacia_ecs::engine::world_transform_3d(Vec3::new(-1.0, 0.0, 0.0), Quat::IDENTITY, Vec3::ONE),
    );
    let point = world.spawn();
    world.add_component(point, PointLight3D::default());
    world.add_component(point, WorldTransform3D::identity());

    let lights = read_uploaded_lights(&mut world);

    assert_eq!(lights.len(), 3);
    assert_eq!(
        lights[0].direction_type[3], 1.0,
        "area lights follow the punctual lights the shadow pass indexes"
    );

    let rect = lights
        .iter()
        .find(|light| light.direction_type[3] == 3.0)
        .expect("rect light was uploaded");
    assert_eq!(
        rect.position_range,
        [1.0, 2.0, 3.0, rect_light.range()],
        "the clusters list a rect light within its range"
    );
    assert_vec_close(&rect.direction_type[..3], rect_rotation * Vec3::Z, "rect normal");
    assert_close(rect.color_intensity[3], rect_light.luminance(), "rect nits");
    assert_vec_close(&rect.shape[..3], rect_rotation * Vec3::X, "rect half width axis");
    assert_close(rect.shape[3], 0.5, "rect half height");
    assert_eq!(rect.params[0], LIGHT_FLAG_CONTACT_SHADOWS);
    assert_eq!(rect.spot_angles[2], SHADOW_SLOT_DISABLED);

    let disc = lights
        .iter()
        .find(|light| light.direction_type[3] == 4.0)
        .expect("disc light was uploaded");
    assert_eq!(
        disc.position_range,
        [-1.0, 0.0, 0.0, disc_light.range()],
        "the clusters list a disc light within its range"
    );
    assert_vec_close(&disc.direction_type[..3], Vec3::Z, "disc normal");
    assert_close(disc.color_intensity[3], disc_light.luminance(), "disc nits");
    assert_vec_close(&disc.shape[..3], Vec3::X * 0.25, "disc radius axis");
    assert_close(disc.shape[3], 0.25, "disc radius");
    assert_eq!(disc.params[0], LIGHT_FLAG_CASTS_SHADOWS);
    assert_eq!(disc.spot_angles[2], SHADOW_SLOT_DISABLED);
}

#[test]
fn contact_mask_bits_follow_uploaded_lights_and_stop_at_32() {
    let Some(mut world) = light_upload_world() else {
        return;
    };
    let mut entities = Vec::new();
    for index in 0..40 {
        let entity = world.spawn();
        world.add_component(
            entity,
            PointLight3D::default()
                .with_contact_shadows(index % 8 != 0)
                .with_casts_shadows(false),
        );
        world.add_component(entity, WorldTransform3D::identity());
        entities.push(entity);
    }
    let check = |lights: &[GpuLight3D], expected_eligible| {
        assert_eq!(lights.len(), 40);
        let mut eligible = 0;
        for light in lights {
            let expected = if light.params[0] & LIGHT_FLAG_CONTACT_SHADOWS != 0 {
                let bit = if eligible < 32 { eligible } else { LIGHT_PARAM_NONE };
                eligible += 1;
                bit
            } else {
                LIGHT_PARAM_NONE
            };
            assert_eq!(
                light.params[1], expected,
                "only the first 32 enabled contact lights may own distinct mask bits"
            );
        }
        assert_eq!(eligible, expected_eligible);
    };
    check(&read_uploaded_lights(&mut world), 35);
    world
        .get_component_mut::<PointLight3D>(entities[1])
        .unwrap()
        .set_contact_shadows(false);
    check(&read_uploaded_lights(&mut world), 34);
}

mod shadow_slots;

#[test]
fn prepare_lights_keeps_shadow_slots_independent_for_co_resident_area_components() {
    let Some(world) = light_upload_world() else {
        return;
    };
    shadow_slots::check_co_resident_components(world);
}

#[test]
fn prepare_lights_new_light_buffer_starts_zeroed_even_over_recycled_memory() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let size = crate::light_buffer::BUFFER_SIZE;
    let mut buffers = BufferStore::new();
    let mut bind_groups = acacia_gpu::BindGroupStore::new();

    let dirty = vec![0xFFu8; size as usize];
    for _ in 0..8 {
        let scratch = buffers.create(
            &gpu,
            &BufferDescriptor::labeled(
                "dirty_light_buffer_seed",
                size,
                BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
            ),
        );
        buffers.write(&gpu, scratch, 0, &dirty).unwrap();
        let _ = pollster::block_on(gpu.read_buffer(buffers.get(scratch).unwrap(), 0..16, None)).unwrap();
        buffers.destroy(scratch).unwrap();
    }

    let light_buffer = LightBuffer3D::new(&gpu, &mut buffers, &mut bind_groups);
    let bytes = pollster::block_on(gpu.read_buffer(buffers.get(light_buffer.buffer).unwrap(), 0..size, None))
        .expect("newly created light buffer can be read back");
    assert!(
        bytes.iter().all(|&byte| byte == 0),
        "new LightBuffer3D must start zeroed before any upload_lights call"
    );
}

#[path = "cloud_cookie.rs"]
mod prepare_lights_cloud_cookie;
#[path = "cookies.rs"]
mod prepare_lights_cookies;

#[test]
fn prepare_lights_skips_baked_lights_and_uploads_realtime_and_mixed() {
    use acacia_light3d::LightBakeMode;

    let Some(mut world) = light_upload_world() else {
        return;
    };
    macro_rules! spawn_mode {
        ($mode:expr, $($light:ty),*) => {$(
            let entity = world.spawn();
            world.add_component(
                entity,
                <$light>::default()
                    .with_bake_mode($mode)
                    .with_contact_shadows(true),
            );
            world.add_component(entity, WorldTransform3D::identity());
        )*};
    }
    spawn_mode!(
        LightBakeMode::Baked,
        DirectionalLight3D,
        PointLight3D,
        SpotLight3D,
        RectLight,
        DiscLight
    );
    assert!(
        read_uploaded_lights(&mut world).is_empty(),
        "Baked lights must upload no GpuLight3D records"
    );

    spawn_mode!(
        LightBakeMode::Realtime,
        DirectionalLight3D,
        PointLight3D,
        SpotLight3D,
        RectLight,
        DiscLight
    );
    spawn_mode!(
        LightBakeMode::Mixed,
        DirectionalLight3D,
        PointLight3D,
        SpotLight3D,
        RectLight,
        DiscLight
    );
    let lights = read_uploaded_lights(&mut world);
    assert_eq!(lights.len(), 10, "only Realtime and Mixed lights upload");
    let kinds: Vec<f32> = lights.iter().map(|light| light.direction_type[3]).collect();
    assert_eq!(kinds, [0.0, 0.0, 1.0, 1.0, 2.0, 2.0, 3.0, 3.0, 4.0, 4.0]);
    for (index, light) in lights.iter().enumerate() {
        assert_eq!(
            light.params[1], index as u32,
            "Baked lights must not consume contact shadow mask bits"
        );
    }
}

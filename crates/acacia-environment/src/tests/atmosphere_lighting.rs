use super::*;
use acacia_ecs::WorldTransform3D;
use acacia_light3d::{AtmosphereLight, AtmosphereTransmittance, DirectionalLight3D};
use acacia_render::CurrentRenderCamera;
use glam::{Quat, Vec3};

fn scene() -> (World, Entity, Entity) {
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<DirectionalLight3D>("DirectionalLight3D");
    let camera = world.spawn();
    world.add_component(camera, WorldTransform3D::default());
    world.insert_resource(CurrentRenderCamera {
        entity: Some(camera),
        is_main: true,
        target_texture: None,
        kind: Some(acacia_render::CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    world.insert_resource(AtmosphereLuts {
        scene: Some(Atmosphere::default()),
        ..Default::default()
    });
    let light = world.spawn();
    world.add_component(
        light,
        DirectionalLight3D::default().with_atmosphere_light(AtmosphereLight::Primary),
    );
    world.add_component(
        light,
        acacia_ecs::Transform3D::identity()
            .with_local_rotation(Quat::from_rotation_arc(
                Vec3::Z,
                -Vec3::new(0.0, 0.05, -1.0).normalize(),
            ))
            .to_world(),
    );
    (world, camera, light)
}

fn primary(world: &mut World) -> Vec3 {
    prepare_atmosphere_lighting(world);
    let transmission = world.resource::<AtmosphereTransmittance>();
    Vec3::from_slice(&transmission.lights[0][..3])
}

#[test]
fn each_output_receives_its_altitude_and_current_sunlight() {
    let (mut world, camera, light) = scene();
    let ground = primary(&mut world);
    assert!(ground.x > ground.y && ground.y > ground.z);
    let mut camera_wt = world.get_component_mut::<WorldTransform3D>(camera).unwrap();
    *camera_wt = acacia_ecs::engine::world_transform_3d(
        Vec3::new(camera_wt.position().x, 20_000.0, camera_wt.position().z),
        camera_wt.rotation(),
        camera_wt.scale(),
    );
    let high = primary(&mut world);
    assert!(high.cmpgt(ground).all());
    let mut camera_wt = world.get_component_mut::<WorldTransform3D>(camera).unwrap();
    *camera_wt = acacia_ecs::engine::world_transform_3d(
        Vec3::new(camera_wt.position().x, 0.0, camera_wt.position().z),
        camera_wt.rotation(),
        camera_wt.scale(),
    );
    assert_eq!(primary(&mut world), ground);
    let mut light_wt = world.get_component_mut::<WorldTransform3D>(light).unwrap();
    *light_wt = acacia_ecs::engine::world_transform_3d(
        light_wt.position(),
        Quat::from_rotation_arc(Vec3::Z, Vec3::Y),
        light_wt.scale(),
    );
    assert_eq!(primary(&mut world), Vec3::ZERO);
}

/// The light the renderer shades the ground with, from the world's one
/// directional light: its color times its intensity, as uploaded.
fn ground_light(world: &mut World, gpu: &acacia_gpu::GpuDevice) -> Vec3 {
    use acacia_ecs::{IntoSystem, System};
    use acacia_gpu::{BindGroupStore, BufferStore, FrameUploadBatch};
    use acacia_light3d::{DiscLight, PointLight3D, RectLight, SpotLight};
    use acacia_material::{GpuLight3D, LightBuffer3D, prepare_lights};
    world.register_component::<PointLight3D>("PointLight3D");
    world.register_component::<SpotLight>("SpotLight");
    world.register_component::<RectLight>("RectLight");
    world.register_component::<DiscLight>("DiscLight");
    let mut buffers = BufferStore::new();
    let lights = LightBuffer3D::new(gpu, &mut buffers, &mut BindGroupStore::new());
    let buffer = lights.buffer;
    world.insert_resource(buffers);
    world.insert_resource(lights);
    world.insert_resource(FrameUploadBatch::new());
    let mut system = prepare_lights.into_system();
    system.initialize(world);
    system.run(world);
    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    uploads.submit(gpu).expect("the lights upload");
    assert_eq!(world.resource::<LightBuffer3D>().count, 1);
    let buffers = world.resource::<BufferStore>();
    let end = 16 + std::mem::size_of::<GpuLight3D>() as u64;
    let bytes = pollster::block_on(gpu.read_buffer(buffers.get(buffer).unwrap(), 16..end, None))
        .expect("the uploaded light reads back");
    let [r, g, b, intensity] = bytemuck::pod_read_unaligned::<GpuLight3D>(&bytes).color_intensity;
    Vec3::new(r, g, b) * intensity
}

#[test]
fn a_tinted_sun_lights_the_sky_and_the_ground_alike() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    // The linear light of sRGB 1, 0.5 and 0.25, and of white.
    for (color, light) in [
        (Vec3::new(1.0, 0.5, 0.25), Vec3::new(1.0, 0.214_041_14, 0.050_876_09)),
        (Vec3::ONE, Vec3::ONE),
    ] {
        let (mut world, _, entity) = scene();
        let mut sun = world.get_component_mut::<DirectionalLight3D>(entity).unwrap();
        sun.set_color(acacia_core::Color::new(color.x, color.y, color.z, 1.0))
            .unwrap();
        sun.set_intensity(1000.0).unwrap();
        let expected = light * 1000.0;
        let sky = sky_view::atmosphere_lights(&world, 1.0)[0].illuminance();
        assert!(
            sky.abs_diff_eq(expected, 1e-3),
            "a sun of color {color} lights the sky with {sky}, expected {expected}"
        );
        assert_eq!(
            ground_light(&mut world, &gpu),
            sky,
            "a sun of color {color} lights the ground as the sky"
        );
    }
}

#[test]
fn missing_atmosphere_or_camera_clears_the_previous_outputs_tint() {
    let (mut world, _, _) = scene();
    assert_ne!(primary(&mut world), Vec3::ONE);
    world.resource_mut::<AtmosphereLuts>().scene = None;
    assert_eq!(primary(&mut world), Vec3::ONE);
    world.resource_mut::<AtmosphereLuts>().scene = Some(Atmosphere::default());
    assert_ne!(primary(&mut world), Vec3::ONE);
    world.resource_mut::<CurrentRenderCamera>().entity = None;
    assert_eq!(primary(&mut world), Vec3::ONE);
}

#[test]
fn zones_change_each_outputs_atmosphere_without_changing_the_scene() {
    use crate::atmosphere_zone::AtmosphereOverride;
    use acacia_core::AssetId;
    use acacia_core::SettingOverride;
    use acacia_loader::Handle;
    use acacia_render::CurrentRenderZones;
    use acacia_zone::engine::{insert_zone_override, prepare_zones, query_zones_3d};
    use acacia_zone::{Zone3D, ZoneLayerMask, ZoneProfile, ZoneQuery, ZoneShape3D};
    let (mut world, _, _) = scene();
    acacia_zone::engine::install_zones(&mut world);
    crate::zone_overrides::ZoneOverrides::register(&mut world);
    let clear = primary(&mut world);
    let mut authored = ZoneProfile::default();
    insert_zone_override(
        &mut authored,
        &world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register()
            .unwrap(),
        AtmosphereOverride {
            haze: SettingOverride::set(7.0),
            ..Default::default()
        },
    )
    .unwrap();
    let profile = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&profile));
    assert!(acacia_loader::engine::handle_set_loaded(&profile, authored));
    let zone = world.spawn();
    world.insert(
        zone,
        Zone3D::default()
            .with_shape(ZoneShape3D::Box {
                size: Vec3::splat(10.0),
            })
            .with_weight(0.5)
            .with_layers(1)
            .with_profile(profile),
    );
    world.insert(zone, WorldTransform3D::default());
    let set_zones = |world: &mut World, layers: u32| {
        prepare_zones(world);
        let query = ZoneQuery::Query3D(query_zones_3d(world, Vec3::ZERO, ZoneLayerMask::new(layers)).unwrap());
        world.insert_resource(CurrentRenderZones { query, anchor: None });
    };
    set_zones(&mut world, 1);
    let actual = primary(&mut world);
    let scene = Atmosphere {
        haze: 4.0,
        ..Default::default()
    };
    let view = sky_view::sky_view(&world, &scene).unwrap();
    let expected = scene
        .medium()
        .transmittance_to_top(view.radius, view.lights[0].direction().y);
    assert!(
        actual.abs_diff_eq(expected, 1e-6),
        "zoned transmission {actual:?}, expected {expected:?}"
    );
    assert!(actual.cmplt(clear).all());
    assert_eq!(world.resource::<AtmosphereLuts>().scene.as_ref().unwrap().haze, 1.0);
    set_zones(&mut world, 2);
    assert_eq!(primary(&mut world), clear);
    set_zones(&mut world, 1);
    assert_eq!(primary(&mut world), actual);
    world.set_component_enabled::<Zone3D>(zone, false);
    set_zones(&mut world, 1);
    assert_eq!(primary(&mut world), clear);
    world.remove_resource::<CurrentRenderZones>();
    assert_eq!(primary(&mut world), clear);
}

use super::*;
use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::WorldTransform3D;
use acacia_light3d::{AtmosphereLight, AtmosphereTransmittance, DirectionalLight3D};
use acacia_render::CurrentRenderCamera;
use acacia_zone::engine::ZoneProfileHandle;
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
            .with_local_rotation(Quat::from_rotation_arc(Vec3::Z, -Vec3::new(0.0, 0.05, -1.0).normalize()).to_script())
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
        camera_wt.rotation().to_glam(),
        camera_wt.scale().to_glam(),
    );
    let high = primary(&mut world);
    assert!(high.cmpgt(ground).all());
    let mut camera_wt = world.get_component_mut::<WorldTransform3D>(camera).unwrap();
    *camera_wt = acacia_ecs::engine::world_transform_3d(
        Vec3::new(camera_wt.position().x, 0.0, camera_wt.position().z),
        camera_wt.rotation().to_glam(),
        camera_wt.scale().to_glam(),
    );
    assert_eq!(primary(&mut world), ground);
    let mut light_wt = world.get_component_mut::<WorldTransform3D>(light).unwrap();
    *light_wt = acacia_ecs::engine::world_transform_3d(
        light_wt.position().to_glam(),
        Quat::from_rotation_arc(Vec3::Z, Vec3::Y),
        light_wt.scale().to_glam(),
    );
    assert_eq!(primary(&mut world), Vec3::ZERO);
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
    use acacia_core::{AssetId, SettingOverride};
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
            .with_shape(ZoneShape3D::cuboid(Vector3::splat(10.0)))
            .unwrap()
            .with_weight(0.5)
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(1))
            .with_profile_handle(profile),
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
        actual.abs_diff_eq(expected.to_glam(), 1e-6),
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

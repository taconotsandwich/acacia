use acacia_core::{AssetId, SettingBlend, SettingOverride, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_loader::Handle;
use acacia_zone::engine::ZoneProfileHandle;
use acacia_zone::engine::insert_zone_override;
use acacia_zone::{Zone3D, ZoneOverride, ZoneOverrideRegistry, ZoneProfile, ZoneShape3D};
use glam::{Quat, Vec3};

use super::*;

fn placed(position: Vec3) -> WorldTransform3D {
    acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, Vec3::ONE)
}

fn zoned_world() -> World {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    acacia_zone::engine::install_zones(&mut world);
    crate::zone_overrides::ZoneOverrides::register(&mut world);
    world
}

/// A 10 m box zone at the origin on zone layer 1 that applies `exposure`.
fn spawn_zone(world: &mut World, exposure: ExposureOverride, weight: f32) {
    let mut authored = ZoneProfile::default();
    insert_zone_override(
        &mut authored,
        &world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register()
            .unwrap(),
        exposure,
    )
    .unwrap();
    let profile = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&profile));
    assert!(acacia_loader::engine::handle_set_loaded(&profile, authored));
    let zone = world.spawn();
    world.add_component(
        zone,
        Zone3D::default()
            .with_shape(ZoneShape3D::cuboid(Vector3::splat(10.0)))
            .unwrap()
            .with_weight(weight)
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(1))
            .with_profile_handle(profile),
    );
    world.add_component(zone, placed(Vec3::ZERO));
}

fn spawn_camera(world: &mut World, camera: Camera3D, position: Option<Vec3>) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, camera);
    if let Some(position) = position {
        world.add_component(entity, placed(position));
    }
    entity
}

fn exposure_of(world: &mut World, entity: Entity) -> CameraExposure {
    acacia_zone::engine::prepare_zones(world);
    let camera = world.get_component::<Camera3D>(entity).unwrap().clone();
    camera_3d_exposure(world, entity, &camera)
}

#[test]
fn zones_blend_the_exposure_of_the_cameras_in_them_by_weight() {
    let mut world = zoned_world();
    let interior = ExposureOverride {
        ev100: SettingOverride::set(6.0),
        compensation: SettingOverride::set(1.0),
        ..ExposureOverride::default()
    };
    spawn_zone(&mut world, interior, 0.5);
    let fixed = camera(Some(ExposureMode::Fixed));

    // Half way from the camera's EV100 12 and compensation 0 to the zone's.
    let inside = spawn_camera(&mut world, fixed.clone(), Some(Vec3::new(1.0, 2.0, 3.0)));
    let exposure = exposure_of(&mut world, inside);
    assert_eq!(exposure.ev100, 9.0);
    assert_eq!(exposure.settings.compensation, 0.5);
    assert_eq!(exposure.settings.min_ev100, -4.0, "a parameter it leaves alone");
    assert!(close(exposure.pre_exposure, 2f32.powf(0.5) / (1.2 * 2f32.powf(9.0))));

    let outside = spawn_camera(&mut world, fixed.clone(), Some(Vec3::new(20.0, 0.0, 0.0)));
    assert_eq!(exposure_of(&mut world, outside).ev100, 12.0);
    let unplaced = spawn_camera(&mut world, fixed.clone(), None);
    assert_eq!(exposure_of(&mut world, unplaced).ev100, 12.0);
    let other_layers = spawn_camera(
        &mut world,
        Camera3D {
            zone_layers: 2,
            ..fixed
        },
        Some(Vec3::ZERO),
    );
    assert_eq!(exposure_of(&mut world, other_layers).ev100, 12.0);
}

#[test]
fn zones_bound_how_far_automatic_exposure_goes() {
    let mut world = zoned_world();
    let dim = ExposureOverride {
        max_ev100: SettingOverride::set(8.0),
        ..ExposureOverride::default()
    };
    spawn_zone(&mut world, dim, 1.0);
    let automatic = camera(Some(ExposureMode::Automatic));
    let inside = spawn_camera(&mut world, automatic.clone(), Some(Vec3::ZERO));
    let outside = spawn_camera(&mut world, automatic, Some(Vec3::splat(20.0)));

    // A view metered at log2 luminance 7 exposes at EV100 10, which the zone
    // caps at 8.
    adapt_automatic_exposure(&mut world, |_, _| Some(7.0));
    assert_eq!(adapted(&world, inside), Some(8.0));
    assert_eq!(adapted(&world, outside), Some(10.0));
    assert_eq!(exposure_of(&mut world, inside).ev100, 8.0);
}

#[test]
fn camera3d_exposure_settings_and_zone_anchor_follow_prepared_queries() {
    let mut world = zoned_world();
    let zone_override = ExposureOverride {
        ev100: SettingOverride::set(4.0),
        ..ExposureOverride::default()
    };
    spawn_zone(&mut world, zone_override, 1.0);
    let anchor = world.spawn();
    world.add_component(anchor, placed(Vec3::ZERO));

    let anchored_camera = Camera3D {
        exposure: ExposureSettings {
            mode: Some(ExposureMode::Fixed),
            ev100: 12.0,
            ..ExposureSettings::default()
        },
        zone_anchor: Some(anchor),
        ..Camera3D::default()
    };
    let entity = spawn_camera(&mut world, anchored_camera.clone(), Some(Vec3::new(30.0, 0.0, 0.0)));
    assert_eq!(anchored_camera.resolve_exposure(None).ev100, 12.0);
    assert_eq!(exposure_of(&mut world, entity).ev100, 4.0);

    // Disabling the anchor falls back to camera position outside the zone.
    world.set_active(anchor, false);
    assert_eq!(exposure_of(&mut world, entity).ev100, 12.0);
    let (fallback_query, resolved_anchor) = camera_3d_zone_query(&world, entity, &anchored_camera, None);
    assert!(fallback_query.is_some());
    assert_eq!(resolved_anchor, None);
}

#[test]
fn the_3d_render_plugin_registers_the_exposure_override() {
    let mut app = acacia_app::App::new();
    app.add_plugin(crate::RenderPlugin3D);
    let registry = app.world.resource::<ZoneOverrideRegistry>();
    let binding = registry.register::<ExposureOverride>().expect("registered");
    let parameters = binding
        .schema()
        .unwrap()
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.blend))
        .collect::<Vec<_>>();
    assert_eq!(
        parameters,
        [
            ("ev100", SettingBlend::Lerp),
            ("compensation", SettingBlend::Lerp),
            ("min_ev100", SettingBlend::Lerp),
            ("max_ev100", SettingBlend::Lerp),
        ]
    );
    assert_eq!(ExposureOverride::schema().type_name, "acacia.render3d.Exposure");
    assert_eq!(
        ExposureOverride::default(),
        ExposureOverride::from_base(&ExposureSettings::default())
    );
}

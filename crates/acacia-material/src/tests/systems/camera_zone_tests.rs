use super::*;
use acacia_core::SettingOverride;
use acacia_core::engine::ToGlam;
use acacia_zone::engine::ZoneProfileHandle;
use acacia_zone::engine::{insert_zone_override, install_zones, prepare_zones};
use acacia_zone::{Zone3D, ZoneLayerMask, ZoneProfile, ZoneQuery, ZoneShape3D};

#[test]
fn camera_jobs_carry_their_zone_position_and_layers() {
    let mut world = acacia_ecs::World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let position = glam::Vec3::new(3.0, -4.0, 5.0);
    let entity = world.spawn();
    world.add_component(entity, Camera3D::default().with_zone_layers(0b1010));
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(position, glam::Quat::IDENTITY, glam::Vec3::ONE),
    );
    let jobs = camera_render_jobs(&world);
    assert_eq!(jobs.len(), 1);
    let output = jobs[0].render_output(None);
    assert_eq!(output.camera_entity(), Some(entity));
    let query = output.zone_query().expect("camera output carries zone query");
    assert!(matches!(&query, ZoneQuery::Query3D(q) if q.point().to_glam() == position));
    assert_eq!(
        acacia_zone::engine::zone_query_layers(query),
        ZoneLayerMask::new(0b1010)
    );
    assert_eq!(output.zone_anchor(), None);
}

#[test]
fn camera_jobs_use_zone_anchor_and_fallback_when_anchor_is_inactive_or_missing_transform() {
    let mut world = acacia_ecs::World::new();
    install_zones(&mut world);
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");

    let binding = {
        let registry = world.resource::<acacia_zone::ZoneOverrideRegistry>();
        let batch = acacia_zone::engine::begin_zone_registration(&registry, "acacia-render3d").unwrap();
        let binding = batch.register::<acacia_render3d::ExposureOverride>().unwrap();
        batch.commit().unwrap();
        binding
    };
    let mut authored = ZoneProfile::default();
    insert_zone_override(
        &mut authored,
        &binding,
        acacia_render3d::ExposureOverride {
            ev100: SettingOverride::set(7.5),
            ..Default::default()
        },
    )
    .unwrap();
    let handle = acacia_loader::Handle::new(acacia_core::AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, authored));
    let profile = handle;
    let zone = world.spawn();
    world.add_component(
        zone,
        Zone3D::default()
            .with_shape(ZoneShape3D::Sphere { radius: 2.0 })
            .with_profile_handle(profile),
    );
    world.add_component(
        zone,
        acacia_ecs::engine::world_transform_3d(glam::Vec3::new(50.0, 0.0, 0.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
    );

    let anchor = world.spawn();
    world.add_component(
        anchor,
        acacia_ecs::engine::world_transform_3d(glam::Vec3::new(50.0, 0.0, 0.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
    );

    let cam_pos = glam::Vec3::new(1.0, 2.0, 3.0);
    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D::default()
            .with_zone_anchor(Some(anchor))
            .with_exposure(acacia_render3d::ExposureSettings {
                ev100: 15.0,
                ..Default::default()
            }),
    );
    world.add_component(
        camera,
        acacia_ecs::engine::world_transform_3d(cam_pos, glam::Quat::IDENTITY, glam::Vec3::ONE),
    );

    prepare_zones(&mut world);
    let jobs = camera_render_jobs(&world);
    assert_eq!(jobs.len(), 1);
    let output = jobs[0].render_output(None);
    assert_eq!(output.zone_anchor(), Some(anchor));
    assert!(matches!(
        output.zone_query(),
        Some(ZoneQuery::Query3D(q)) if q.point().to_glam() == glam::Vec3::new(50.0, 0.0, 0.0)
    ));
    // Anchor resolves exposure cleanly in the same query.
    let expected_pre_exposure = acacia_render3d::ExposureSettings {
        ev100: 7.5,
        ..Default::default()
    }
    .exposure_multiplier_at(7.5);
    assert!((output.pre_exposure() - expected_pre_exposure).abs() < 1e-6);

    // Disable anchor -> falls back to camera transform with anchor cleared.
    world.set_active(anchor, false);
    let jobs = camera_render_jobs(&world);
    let output = jobs[0].render_output(None);
    assert_eq!(output.zone_anchor(), None);
    assert!(matches!(
        output.zone_query(),
        Some(ZoneQuery::Query3D(q)) if q.point().to_glam() == cam_pos
    ));
}

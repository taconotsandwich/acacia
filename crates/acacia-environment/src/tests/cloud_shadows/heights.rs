use super::*;
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, SettingOverride, Vector3};
use acacia_gpu::TexturePool;
use acacia_loader::Handle;
use acacia_render::PlannedRenderView;
use acacia_zone::engine::ZoneProfileHandle;
use acacia_zone::engine::{insert_zone_override, prepare_zones, query_zones_3d};
use acacia_zone::{Zone3D, ZoneLayerMask, ZoneProfile, ZoneQuery, ZoneShape3D};
use glam::{Mat4, Quat, Vec2};

fn qualify(gpu: &GpuDevice) {
    let (mut app, camera, cloud, mut component) = fixture(gpu);
    component.casts_shadows = true;
    component.extinction = 0.001;
    app.world.insert(cloud, component);
    acacia_zone::engine::install_zones(&mut app.world);
    let atmosphere = app.world.spawn();
    app.world.insert(atmosphere, crate::Atmosphere::default());
    let query_point = Vec3::new(1000.0, 1500.0, 0.0);
    let mut authored = ZoneProfile::default();
    insert_zone_override(
        &mut authored,
        &app.world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register()
            .unwrap(),
        crate::atmosphere_zone::AtmosphereOverride {
            sea_level: SettingOverride::set(500.0),
            ..Default::default()
        },
    )
    .unwrap();
    let profile = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&profile));
    assert!(acacia_loader::engine::handle_set_loaded(&profile, authored));
    let zone = app.world.spawn();
    app.world.insert(
        zone,
        Zone3D::default()
            .with_shape(ZoneShape3D::cuboid(Vector3::splat(10.0)))
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(1))
            .with_profile_handle(profile),
    );
    app.world.insert(
        zone,
        acacia_ecs::Transform3D::identity()
            .with_local_position(query_point.to_script())
            .to_world(),
    );
    app.update();
    prepare_zones(&mut app.world);
    let zones = |world: &World, layers| CurrentRenderZones {
        query: ZoneQuery::Query3D(query_zones_3d(world, query_point, ZoneLayerMask::new(layers)).unwrap()),
        anchor: None,
    };
    let other_camera = app.world.spawn();
    let receiver = |camera_entity, zone| PlannedRenderView {
        camera_entity: Some(camera_entity),
        inverse_view_projection: Mat4::from_scale_rotation_translation(
            Vec3::new(1000.0, 2000.0, 1000.0),
            Quat::IDENTITY,
            query_point,
        ),
        clip_margin: Vec2::ZERO,
        zones: Some(zone),
        environment_effects: EnvironmentEffects::CLOUDS,
        capture: false,
    };
    let frames = vec![
        receiver(camera, zones(&app.world, 1)),
        receiver(other_camera, zones(&app.world, 2)),
    ];
    app.world.insert_resource(FrameRenderViews(frames));
    let sun = app.world.spawn();
    app.world.insert_resource(CloudShadowSun {
        entity: sun,
        direction: Vec3::NEG_Y,
    });

    let scene_zones = zones(&app.world, 1);
    let scene_field = field_for_query(&mut app.world, CloudQuery::View(Some(scene_zones)), 1.0)
        .unwrap()
        .unwrap();
    let environment_field = field_for_query(&mut app.world, CloudQuery::EnvironmentOrigin, 1.0)
        .unwrap()
        .unwrap();
    assert_eq!(scene_field.key.params.layer[0], 1500.0);
    assert_eq!(environment_field.key.params.layer[0], 1000.0);
    assert!(Arc::ptr_eq(&scene_field.noise, &environment_field.noise));

    prepare_frame(&mut app.world).unwrap();
    let mut graph = RhiRenderGraph::frame_scoped(64, 64);
    build_frame(&mut graph, &app.world);
    build_frame(&mut graph, &app.world);
    assert_eq!(graph.pass_count(), 1);
    crate::gpu_tests::execute(&mut app, gpu, &mut graph, &mut TexturePool::new());
    let state = app.world.resource::<CloudShadows>();
    assert_eq!(state.fields.len(), 2);
    assert_eq!(state.produced_frames.load(Ordering::Relaxed), 1);
    assert_eq!(state.field_dispatches.load(Ordering::Relaxed), 2);
    assert_ne!(state.fields[0].metadata.tile, state.fields[1].metadata.tile);
    let volume = state.volume.as_ref().unwrap();
    assert_eq!(volume.side, 128);
    for field in &state.fields {
        let values = super::filter::sample(gpu, &volume.view, &field.metadata, &[[1000.0, 1400.0, 500.0, 0.0]]);
        if field.key.density[0] == 1500.0 {
            assert_eq!(values[0][0], 1.0, "the shifted layer is wholly above a downward ray");
        } else {
            assert_eq!(field.key.density[0], 1000.0);
            assert!(values[0][0] < 0.9, "the other output remains inside its own layer");
        }
    }
    let retained = state.fields[0].key.clone();
    drop(state);

    // Scene captures keep their actual query; capture=true never selects
    // EnvironmentOrigin or changes the density height to the origin's field.
    app.world.resource_mut::<CurrentRenderCameraOutput>().capture = true;
    let capture_zones = zones(&app.world, 1);
    app.world.insert_resource(capture_zones.clone());
    let scene_capture = field_for_query(&mut app.world, CloudQuery::View(Some(capture_zones.clone())), 1.0)
        .unwrap()
        .unwrap();
    assert_eq!(scene_capture.key.params.layer[0], 1500.0);
    crate::gpu_tests::clouds::noise(&mut app, gpu, [128; 2]);
    let replacement = field_for_query(&mut app.world, CloudQuery::View(Some(capture_zones)), 1.0)
        .unwrap()
        .unwrap();
    assert!(!Arc::ptr_eq(&retained.noise, &replacement.noise));
    assert!(
        OpticalKey::new(
            &replacement,
            CloudShadowSun {
                entity: sun,
                direction: Vec3::NEG_Y
            }
        )
        .unwrap()
            != retained
    );
}

#[test]
fn distinct_resolved_heights_share_one_producer_and_keep_capture_queries_and_noise_identity() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    qualify(&gpu);
}

#[test]
fn portable_distinct_resolved_heights_share_one_producer_and_keep_capture_queries_and_noise_identity() {
    let Some(gpu) = crate::gpu_tests::portable_gpu() else {
        return;
    };
    qualify(&gpu);
}

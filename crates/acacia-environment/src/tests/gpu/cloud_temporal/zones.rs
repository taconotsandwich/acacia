use super::*;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, SettingOverride};
use acacia_loader::Handle;
use acacia_zone::engine::ZoneProfileHandle;
use acacia_zone::engine::insert_zone_override;
use acacia_zone::{Zone3D, ZoneProfile, ZoneShape3D};

fn zone(fixture: &mut Fixture, center: Vec3, radius: f32, coverage: f32, weight: f32) -> Entity {
    let mut authored = ZoneProfile::default();
    insert_zone_override(
        &mut authored,
        &fixture
            .scene
            .app
            .world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register()
            .unwrap(),
        crate::cloud_zone::VolumetricCloudsOverride {
            coverage: SettingOverride::set(coverage),
        },
    )
    .unwrap();
    let profile = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&profile));
    assert!(acacia_loader::engine::handle_set_loaded(&profile, authored));
    let entity = fixture.scene.app.world.spawn();
    fixture.scene.app.world.insert(
        entity,
        Zone3D::default()
            .with_shape(ZoneShape3D::sphere(radius))
            .unwrap()
            .with_weight(weight)
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(2))
            .with_profile_handle(profile),
    );
    fixture.scene.app.world.insert(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(center.to_script())
            .to_world(),
    );
    entity
}

fn qualify(gpu: &GpuDevice) {
    let mut zoned = Fixture::new(gpu, 0.0, false);
    let mut authored = Fixture::new(gpu, 0.0, false);
    assert!(zoned.scene.app.world.resource::<CloudNoiseState>().textures.is_none());
    let a = View {
        position: Vec3::new(12_000.0, 0.0, 0.0),
        layers: 2,
        span: 8000.0,
        ..zoned.view(1)
    };
    let b = View {
        camera: zoned.scene.app.world.spawn(),
        target: 2,
        position: Vec3::new(24_000.0, 0.0, 0.0),
        ..a
    };
    let zone = zone(&mut zoned, a.position, 2000.0, 1.0, 0.5);
    let options = Options::default();
    let clear = zoned.render(gpu, b, options);
    assert!(clear.raw.is_none());
    assert!(
        zoned.scene.app.world.resource::<CloudNoiseState>().textures.is_none(),
        "an all-clear output must not eagerly upload noise"
    );
    let inside = zoned.render(gpu, a, options);
    zoned.finish_frame();
    assert!(
        zoned.scene.app.world.resource::<CloudNoiseState>().textures.is_some(),
        "first positive resolved view must lazily make the one noise pair"
    );
    authored.clouds().coverage = 0.5;
    let authored_view = View {
        camera: authored.scene.camera,
        ..a
    };
    let expected = authored.frame(gpu, authored_view, options);
    same_image(inside.image(), expected.image(), 0.002);
    assert!(
        inside.image().iter().any(|pixel| pixel.w < 0.99),
        "coverage oracle must contain positive extinction"
    );
    for _ in 0..16 {
        zoned.render(gpu, b, options);
        zoned.render(gpu, a, options);
        zoned.finish_frame();
        authored.frame(gpu, authored_view, options);
    }
    let reversed_a = zoned.render(gpu, a, options);
    let reversed_b = zoned.render(gpu, b, options);
    zoned.finish_frame();
    // Compare the same temporal phase/history; the authored field has no zones
    // or second output, so output-order contamination still changes only zoned A.
    let expected_reversed = authored.frame(gpu, authored_view, options);
    assert_eq!(reversed_a.frame, expected_reversed.frame);
    same_image(reversed_a.image(), expected_reversed.image(), 0.004);
    assert!(reversed_b.raw.is_none());
    let moved = zoned.frame(
        gpu,
        View {
            position: b.position,
            ..a
        },
        options,
    );
    assert!(
        moved.raw.is_none(),
        "leaving the zone removes this output's cloud field"
    );
    let authored_outside = authored.frame(
        gpu,
        View {
            position: b.position,
            ..authored_view
        },
        Options {
            clouds: false,
            ..options
        },
    );
    assert!(authored_outside.raw.is_none());
    let entered = zoned.frame(gpu, a, options);
    let expected_entered = authored.frame(gpu, authored_view, options);
    assert_eq!(entered.skipped(), 0);
    assert_eq!(expected_entered.skipped(), 0);
    assert_eq!(entered.frame, expected_entered.frame);
    same_image(entered.image(), expected_entered.image(), 0.004);
    let excluded = zoned.frame(gpu, View { layers: 1, ..a }, options);
    assert!(
        excluded.raw.is_none(),
        "zone layers are independent of geometry culling"
    );
    let authored_excluded = authored.frame(
        gpu,
        View {
            layers: 1,
            ..authored_view
        },
        Options {
            clouds: false,
            ..options
        },
    );
    assert!(authored_excluded.raw.is_none());

    // Capture keys resolve at the stable origin even after a local view prepared.
    let empty_origin = cloud_render::capture_field(&mut zoned.scene.app.world);
    assert!(empty_origin.is_none());
    let mut zone_wt = zoned
        .scene
        .app
        .world
        .get_component_mut::<WorldTransform3D>(zone)
        .unwrap();
    *zone_wt =
        acacia_ecs::engine::world_transform_3d(Vec3::ZERO, zone_wt.rotation().to_glam(), zone_wt.scale().to_glam());
    acacia_zone::engine::prepare_zones(&mut zoned.scene.app.world);
    let origin = cloud_render::capture_field(&mut zoned.scene.app.world).unwrap();
    assert_eq!(origin.key.params.layer[2], 0.5);
    assert_eq!(origin.key.params.offset[3], 1.0);
    let mut zone_wt = zoned
        .scene
        .app
        .world
        .get_component_mut::<WorldTransform3D>(zone)
        .unwrap();
    *zone_wt =
        acacia_ecs::engine::world_transform_3d(a.position, zone_wt.rotation().to_glam(), zone_wt.scale().to_glam());
    acacia_zone::engine::prepare_zones(&mut zoned.scene.app.world);
    assert!(cloud_render::capture_field(&mut zoned.scene.app.world).is_none());
    let after_capture = zoned.render(gpu, a, options);
    let expected_after_capture = authored.render(gpu, authored_view, options);
    assert_eq!(after_capture.frame, expected_after_capture.frame);
    same_image(after_capture.image(), expected_after_capture.image(), 0.004);
    let noise = zoned.scene.app.world.resource::<CloudNoiseState>();
    assert_eq!(
        noise.textures.as_ref().unwrap()[0].width(),
        crate::cloud_noise::BASE_SIZE
    );
    assert_eq!(
        noise.textures.as_ref().unwrap()[1].width(),
        crate::cloud_noise::DETAIL_SIZE
    );
    drop(noise);
    zoned.finish_frame();
    authored.finish_frame();

    let sky = super::super::capture::cubemap(&mut zoned.scene.app, gpu, 16, &[[[128, 192, 255, 255]; 6]]);
    zoned.scene.app.world.insert_resource(acacia_render3d::skybox::Skybox {
        cubemap: sky,
        intensity: 100.0,
        rotation: 0.0,
        enabled: true,
    });
    assert_eq!(super::super::render(&mut zoned.scene.app, gpu), [super::super::CAPTURE]);
    let clear_capture = super::super::capture::read_capture(&zoned.scene.app, gpu);
    let count = zoned
        .scene
        .app
        .world
        .resource::<crate::environment_capture::EnvironmentCapture>()
        .count();
    zoned.frame(
        gpu,
        a,
        Options {
            exposure: 4.0,
            ..options
        },
    );
    assert!(super::super::render(&mut zoned.scene.app, gpu).is_empty());
    assert_eq!(
        zoned
            .scene
            .app
            .world
            .resource::<crate::environment_capture::EnvironmentCapture>()
            .count(),
        count,
        "entering a local view zone cannot recapture the stable origin"
    );
    assert_eq!(
        super::super::capture::read_capture(&zoned.scene.app, gpu),
        clear_capture
    );
    let mut zone_wt = zoned
        .scene
        .app
        .world
        .get_component_mut::<WorldTransform3D>(zone)
        .unwrap();
    *zone_wt =
        acacia_ecs::engine::world_transform_3d(Vec3::ZERO, zone_wt.rotation().to_glam(), zone_wt.scale().to_glam());
    assert_eq!(super::super::render(&mut zoned.scene.app, gpu), [super::super::CAPTURE]);
    assert_eq!(
        zoned
            .scene
            .app
            .world
            .resource::<crate::environment_capture::EnvironmentCapture>()
            .count(),
        count + 1
    );
    let captured = super::super::capture::read_capture(&zoned.scene.app, gpu);
    assert!(
        captured
            .iter()
            .zip(&clear_capture)
            .any(|(a, b)| (*a - *b).abs().max_element() > 0.01)
    );
    super::super::capture_sh::check_captured_coefficients(&zoned.scene.app, gpu, "zoned cloud coverage");
    let sky = super::super::capture::cubemap(&mut authored.scene.app, gpu, 16, &[[[128, 192, 255, 255]; 6]]);
    authored
        .scene
        .app
        .world
        .insert_resource(acacia_render3d::skybox::Skybox {
            cubemap: sky,
            intensity: 100.0,
            rotation: 0.0,
            enabled: true,
        });
    assert_eq!(
        super::super::render(&mut authored.scene.app, gpu),
        [super::super::CAPTURE]
    );
    let expected_capture = super::super::capture::read_capture(&authored.scene.app, gpu);
    let error = captured
        .iter()
        .zip(&expected_capture)
        .map(|(a, b)| (*a - *b).abs().max_element())
        .fold(0.0, f32::max);
    assert!(
        error < 0.004,
        "zoned capture must equal authored resolved coverage at unit exposure: {error}"
    );
    let mut zone_wt = zoned
        .scene
        .app
        .world
        .get_component_mut::<WorldTransform3D>(zone)
        .unwrap();
    *zone_wt =
        acacia_ecs::engine::world_transform_3d(a.position, zone_wt.rotation().to_glam(), zone_wt.scale().to_glam());
    assert_eq!(super::super::render(&mut zoned.scene.app, gpu), [super::super::CAPTURE]);
    assert_eq!(
        super::super::capture::read_capture(&zoned.scene.app, gpu),
        clear_capture
    );
}

#[test]
fn native_cloud_zone_coverage_matches_authored_transport_from_a_cold_zero_field() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        qualify(&gpu);
    }
}
#[test]
fn portable_cloud_zone_coverage_matches_authored_transport_from_a_cold_zero_field() {
    if let Some(gpu) = super::super::portable_gpu() {
        qualify(&gpu);
    }
}

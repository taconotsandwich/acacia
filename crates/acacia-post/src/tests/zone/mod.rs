use acacia_core::{AssetId, SettingBlend, Vector3};
use acacia_loader::Handle;
use acacia_render::engine::RhiRenderGraph;
use acacia_zone::engine::ZoneProfileHandle;
use acacia_zone::engine::{insert_zone_override, prepare_zones, query_zones_2d, query_zones_3d};
use acacia_zone::{Zone2D, Zone3D, ZoneLayerMask, ZoneOverrideRegistry, ZoneProfile, ZoneQuery, ZoneShape3D};
use glam::{Quat, Vec2, Vec3};

#[derive(Clone, Copy)]
enum ZonePoint {
    Point2D(Vec2),
    Point3D(Vec3),
}

use super::*;
use crate::{AcaciaBloomFeature, AcaciaColorGradingFeature, AcaciaTonemapFeature};

fn zoned_world() -> World {
    let mut world = World::new();
    acacia_zone::engine::install_zones(&mut world);
    ZoneOverrides::register(&mut world);
    world
}

fn loaded(profile: ZoneProfile) -> Handle<ZoneProfile> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, profile));
    handle
}

/// A 10 m box zone at the origin on zone layer 1 that applies `profile`.
fn spawn_zone(world: &mut World, profile: ZoneProfile, weight: f32) {
    let zone = world.spawn();
    world.add_component(
        zone,
        Zone3D::default()
            .with_shape(ZoneShape3D::cuboid(Vector3::splat(10.0)))
            .unwrap()
            .with_weight(weight)
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(1))
            .with_profile_handle(loaded(profile)),
    );
    world.add_component(
        zone,
        acacia_ecs::engine::world_transform_3d(Vec3::ZERO, Quat::IDENTITY, Vec3::ONE),
    );
}

/// Build the views that follow as a camera at `point` on zone `layers`.
fn view_at(world: &mut World, point: ZonePoint, layers: u32) {
    prepare_zones(world);
    let layers = ZoneLayerMask::new(layers);
    let query = match point {
        ZonePoint::Point2D(p) => ZoneQuery::Query2D(query_zones_2d(world, p, layers).unwrap()),
        ZonePoint::Point3D(p) => ZoneQuery::Query3D(query_zones_3d(world, p, layers).unwrap()),
    };
    world.insert_resource(CurrentRenderZones { query, anchor: None });
}

/// A zone look that dims the bloom, greys the image and steepens the tone
/// curve.
fn dim_grey_look(world: &World) -> ZoneProfile {
    let registry = world.resource::<ZoneOverrideRegistry>();
    let mut profile = ZoneProfile::default();
    insert_zone_override(
        &mut profile,
        &registry.register().unwrap(),
        BloomOverride {
            threshold: SettingOverride::set(2.0),
            intensity: SettingOverride::set(0.0),
            ..BloomOverride::default()
        },
    )
    .unwrap();
    insert_zone_override(
        &mut profile,
        &registry.register().unwrap(),
        ColorGradingOverride {
            saturation: SettingOverride::set(0.0),
            ..ColorGradingOverride::default()
        },
    )
    .unwrap();
    insert_zone_override(
        &mut profile,
        &registry.register().unwrap(),
        TonemapOverride {
            contrast: SettingOverride::set(2.0),
        },
    )
    .unwrap();
    profile
}

#[test]
fn zones_blend_the_look_of_the_views_in_them_by_weight() {
    let mut world = zoned_world();
    let look = dim_grey_look(&world);
    spawn_zone(&mut world, look, 0.5);
    let bloom = AcaciaBloomFeature::new();
    let grading = AcaciaColorGradingFeature::new();
    let tonemap = AcaciaTonemapFeature::new();

    // Half way from the renderer's settings to the zone's.
    view_at(&mut world, ZonePoint::Point3D(Vec3::new(1.0, 2.0, 3.0)), 1);
    let view_bloom = bloom.view_config(&world);
    assert_eq!(view_bloom.threshold, 1.5);
    assert_eq!(view_bloom.intensity, 0.4);
    assert_eq!(view_bloom.scatter, 0.7, "a parameter it leaves alone");
    assert_eq!(view_bloom.max_iterations, 6, "a cost the renderer keeps");
    let view_grading = grading.view_config(&world);
    assert_eq!(view_grading.saturation, 0.5);
    assert_eq!(view_grading.contrast, 1.0, "a parameter it leaves alone");
    assert_eq!(view_grading.mode, ColorGradingMode::Simple);
    assert_eq!(tonemap.view_config(&world).contrast, 1.5);

    // Outside the zone, off its layers and outside any view: the renderer's.
    view_at(&mut world, ZonePoint::Point3D(Vec3::new(20.0, 0.0, 0.0)), 1);
    assert_eq!(bloom.view_config(&world), bloom.config());
    assert_eq!(grading.view_config(&world), grading.config());
    assert_eq!(tonemap.view_config(&world).contrast, 1.0);
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 2);
    assert_eq!(bloom.view_config(&world), bloom.config());
    world.remove_resource::<CurrentRenderZones>();
    assert_eq!(bloom.view_config(&world), bloom.config());
    assert_eq!(tonemap.view_config(&world).contrast, 1.0);
}

#[derive(Debug, Clone, Copy, Default, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.post.test.Other", resolve_mode = Ordered)]
struct OtherPackageOverride {
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(1.0) })]
    value: SettingOverride<f32>,
}

#[test]
fn zones_still_reach_the_views_after_another_package_registers() {
    let mut world = zoned_world();
    let look = dim_grey_look(&world);
    spawn_zone(&mut world, look, 1.0);
    let batch =
        acacia_zone::engine::begin_zone_registration(&world.resource::<ZoneOverrideRegistry>(), "other-package")
            .unwrap();
    batch.register::<OtherPackageOverride>().unwrap();
    batch.commit().unwrap();
    let tonemap = AcaciaTonemapFeature::new();

    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 1);
    assert_eq!(tonemap.view_config(&world).contrast, 2.0);
}

#[test]
fn a_global_2d_zone_tunes_the_views_of_2d_cameras_only() {
    let mut world = zoned_world();
    let zone = world.spawn();
    let profile = loaded({
        let binding = world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register()
            .unwrap();
        let mut profile = ZoneProfile::default();
        insert_zone_override(
            &mut profile,
            &binding,
            TonemapOverride {
                contrast: SettingOverride::set(0.5),
            },
        )
        .unwrap();
        profile
    });
    world.add_component(zone, Zone2D::default().with_profile_handle(profile));
    let tonemap = AcaciaTonemapFeature::new();

    view_at(&mut world, ZonePoint::Point2D(Vec2::new(-40.0, 7.0)), 1);
    assert_eq!(tonemap.view_config(&world).contrast, 0.5);
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 1);
    assert_eq!(tonemap.view_config(&world).contrast, 1.0);
}

const HDR: acacia_rhi::TextureFormat = acacia_rhi::TextureFormat::Rgba16Float;

/// The passes that run when `features` build a view of `world` between a
/// lighting pass and the presentation of `ldr`, in order.
fn passes_that_run(world: &World, features: &[&dyn acacia_render::engine::NativeRenderFeature]) -> Vec<String> {
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("lighting", |b| {
        b.write_color("hdr", HDR);
    });
    for feature in features {
        acacia_render::engine::run_feature_passes(*feature, &mut graph, world);
    }
    graph.import_texture("swapchain", acacia_gpu::GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");
    let compiled = graph.compile().expect("graph should compile");
    acacia_render::debug::compiled_pass_names(&graph, &compiled)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// A zone that switches bloom and grading off.
fn plain_look(world: &World) -> ZoneProfile {
    let registry = world.resource::<ZoneOverrideRegistry>();
    let mut profile = ZoneProfile::default();
    insert_zone_override(
        &mut profile,
        &registry.register().unwrap(),
        BloomOverride {
            enabled: SettingOverride::set(false),
            ..BloomOverride::default()
        },
    )
    .unwrap();
    insert_zone_override(
        &mut profile,
        &registry.register().unwrap(),
        ColorGradingOverride {
            enabled: SettingOverride::set(false),
            ..ColorGradingOverride::default()
        },
    )
    .unwrap();
    profile
}

#[test]
fn a_zone_switches_bloom_and_grading_off_once_it_reaches_half_weight() {
    let bloom = AcaciaBloomFeature::new();
    let grading = AcaciaColorGradingFeature::new();
    let tonemap = AcaciaTonemapFeature::new();
    let features: [&dyn acacia_render::engine::NativeRenderFeature; 3] = [&bloom, &grading, &tonemap];
    let mut world = zoned_world();
    let look = plain_look(&world);
    spawn_zone(&mut world, look, 0.5);
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 1);

    assert_eq!(passes_that_run(&world, &features), ["lighting", "tonemap", "composite"]);

    let mut faint = zoned_world();
    let look = plain_look(&faint);
    spawn_zone(&mut faint, look, 0.25);
    view_at(&mut faint, ZonePoint::Point3D(Vec3::ZERO), 1);
    assert_eq!(
        passes_that_run(&faint, &features),
        [
            "lighting",
            "bloom_prefilter",
            "bloom_blur_x",
            "bloom_blur",
            "bloom_combine",
            "color_grading",
            "tonemap",
            "composite",
        ]
    );
}

#[test]
fn a_zone_cannot_add_an_effect_the_renderer_switches_off() {
    let bloom = AcaciaBloomFeature::with_config(BloomConfig {
        enabled: false,
        ..BloomConfig::default()
    });
    let grading = AcaciaColorGradingFeature::with_config(ColorGradingConfig {
        mode: ColorGradingMode::Off,
        ..ColorGradingConfig::default()
    });
    let tonemap = AcaciaTonemapFeature::new();
    let mut world = zoned_world();
    let mut switched_on = ZoneProfile::default();
    insert_zone_override(
        &mut switched_on,
        &world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register()
            .unwrap(),
        BloomOverride {
            enabled: SettingOverride::set(true),
            ..BloomOverride::default()
        },
    )
    .unwrap();
    insert_zone_override(
        &mut switched_on,
        &world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register()
            .unwrap(),
        ColorGradingOverride {
            enabled: SettingOverride::set(true),
            ..ColorGradingOverride::default()
        },
    )
    .unwrap();
    spawn_zone(&mut world, switched_on, 1.0);
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 1);

    assert_eq!(
        passes_that_run(&world, &[&bloom, &grading, &tonemap]),
        ["lighting", "tonemap", "composite"]
    );
}

#[test]
fn the_post_effects_register_their_zone_overrides() {
    let mut world = World::new();
    ZoneOverrides::register(&mut world);
    let registry = world.resource::<ZoneOverrideRegistry>();

    let bloom = registry
        .register::<BloomOverride>()
        .expect("registered")
        .schema()
        .unwrap()
        .clone();
    assert_eq!(
        bloom
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.blend))
            .collect::<Vec<_>>(),
        [
            ("enabled", SettingBlend::Step),
            ("threshold", SettingBlend::Lerp),
            ("intensity", SettingBlend::Lerp),
            ("scatter", SettingBlend::Lerp),
        ]
    );
    let grading = registry
        .register::<ColorGradingOverride>()
        .expect("registered")
        .schema()
        .unwrap()
        .clone();
    assert_eq!(
        grading
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.blend))
            .collect::<Vec<_>>(),
        [
            ("enabled", SettingBlend::Step),
            ("post_exposure", SettingBlend::Lerp),
            ("contrast", SettingBlend::Lerp),
            ("saturation", SettingBlend::Lerp),
            ("temperature", SettingBlend::Lerp),
            ("tint", SettingBlend::Lerp),
        ]
    );
    let tonemap = registry
        .register::<TonemapOverride>()
        .expect("registered")
        .schema()
        .unwrap()
        .clone();
    assert_eq!(
        tonemap
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.blend))
            .collect::<Vec<_>>(),
        [("contrast", SettingBlend::Lerp)]
    );

    assert_eq!(BloomOverride::schema().type_name, "acacia.post.Bloom");
    assert_eq!(ColorGradingOverride::schema().type_name, "acacia.post.ColorGrading");
    assert_eq!(TonemapOverride::schema().type_name, "acacia.post.Tonemap");
    assert_eq!(
        BloomOverride::default(),
        BloomOverride::from_base(&BloomConfig::default())
    );
    assert_eq!(
        ColorGradingOverride::default(),
        ColorGradingOverride::from_base(&ColorGradingConfig::default())
    );
    assert_eq!(
        TonemapOverride::default(),
        TonemapOverride::from_base(&TonemapConfig::default())
    );
}

#[test]
fn camera_render_overrides_layer_between_renderer_and_zone_for_shared_post_effects() {
    use crate::{AcaciaAntiAliasingFeature, AntiAliasingMode};
    use acacia_core::SettingValue;
    use acacia_render::CameraRenderOverrides;

    let mut world = zoned_world();
    world.register_component::<CameraRenderOverrides>("CameraRenderOverrides");
    let camera = world.spawn();
    let mut overrides = CameraRenderOverrides::default();
    overrides.set_feature_enabled("acacia::bloom", true);
    overrides.set_feature_setting("acacia::bloom", "threshold", SettingValue::Float(1.4));
    overrides.set_feature_setting("acacia::bloom", "intensity", SettingValue::Float(0.6));
    overrides.set_feature_enabled("acacia::color_grading", false);
    overrides.set_feature_setting("acacia::color_grading", "saturation", SettingValue::Float(0.8));
    overrides.set_feature_setting("acacia::tonemap", "contrast", SettingValue::Float(1.2));
    overrides.set_feature_enabled("acacia::anti_aliasing", false);
    overrides.set_feature_setting("acacia::anti_aliasing", "quality", SettingValue::UInt(5));
    world.add_component(camera, overrides);
    world.insert_resource(acacia_render::camera::CurrentRenderCamera {
        entity: Some(camera),
        is_main: true,
        target_texture: None,
        kind: Some(acacia_render::CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });

    // Renderer has bloom disabled; CameraRenderOverrides enables and tunes it.
    let bloom = AcaciaBloomFeature::with_config(BloomConfig {
        enabled: false,
        threshold: 1.0,
        intensity: 0.8,
        ..BloomConfig::default()
    });
    let grading = AcaciaColorGradingFeature::new();
    let tonemap = AcaciaTonemapFeature::new();
    let aa = AcaciaAntiAliasingFeature::new();

    // Without a zone, CameraRenderOverrides wins over renderer.
    let bloom_cam = bloom.view_config(&world);
    assert!(bloom_cam.enabled);
    assert!((bloom_cam.threshold - 1.4).abs() < 1e-6);
    assert!((bloom_cam.intensity - 0.6).abs() < 1e-6);
    assert_eq!(grading.view_config(&world).mode, ColorGradingMode::Off);
    assert!((grading.view_config(&world).saturation - 0.8).abs() < 1e-6);
    assert!((tonemap.view_config(&world).contrast - 1.2).abs() < 1e-6);
    assert_eq!(aa.view_config(&world).mode, AntiAliasingMode::None);
    assert_eq!(aa.view_config(&world).quality, 5);
    assert_eq!(
        passes_that_run(&world, &[&bloom, &grading, &tonemap]),
        [
            "lighting",
            "bloom_prefilter",
            "bloom_blur_x",
            "bloom_blur",
            "bloom_combine",
            "tonemap",
            "composite",
        ]
    );

    // With a full-weight Zone, Zone wins over CameraRenderOverrides:
    // Zone disables bloom and re-enables color grading while overriding contrast/saturation.
    let profile = {
        let registry = world.resource::<ZoneOverrideRegistry>();
        let mut profile = ZoneProfile::default();
        insert_zone_override(
            &mut profile,
            &registry.register().unwrap(),
            BloomOverride {
                enabled: SettingOverride::set(false),
                threshold: SettingOverride::set(2.2),
                ..BloomOverride::default()
            },
        )
        .unwrap();
        insert_zone_override(
            &mut profile,
            &registry.register().unwrap(),
            ColorGradingOverride {
                enabled: SettingOverride::set(true),
                saturation: SettingOverride::set(0.25),
                ..ColorGradingOverride::default()
            },
        )
        .unwrap();
        insert_zone_override(
            &mut profile,
            &registry.register().unwrap(),
            TonemapOverride {
                contrast: SettingOverride::set(1.8),
            },
        )
        .unwrap();
        profile
    };
    spawn_zone(&mut world, profile, 1.0);
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 1);

    let bloom_zone = bloom.view_config(&world);
    assert!(!bloom_zone.enabled);
    assert!((bloom_zone.threshold - 2.2).abs() < 1e-6);
    assert!((bloom_zone.intensity - 0.6).abs() < 1e-6);
    let grading_zone = grading.view_config(&world);
    assert_eq!(grading_zone.mode, ColorGradingMode::Simple);
    assert!((grading_zone.saturation - 0.25).abs() < 1e-6);
    assert!((tonemap.view_config(&world).contrast - 1.8).abs() < 1e-6);
    assert_eq!(
        passes_that_run(&world, &[&bloom, &grading, &tonemap]),
        ["lighting", "color_grading", "tonemap", "composite"]
    );
}

#[cfg(feature = "post3d")]
mod camera;

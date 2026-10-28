use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_loader::Handle;
use acacia_render::{RenderFeature, RenderGraph, ZonePoint};
use acacia_zone::{Zone2D, Zone3D, ZoneBlend, ZoneOverrideRegistry, ZoneProfile, ZoneShape3D};
use glam::{Quat, Vec2, Vec3};

use super::*;
use crate::{BloomFeature, ColorGradingFeature, TonemapFeature};

fn zoned_world() -> World {
    let mut world = World::new();
    acacia_zone::install(&mut world);
    register_zone_overrides(&mut world);
    world
}

fn loaded(profile: ZoneProfile) -> Handle<ZoneProfile> {
    let handle = Handle::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(handle.set_loaded(profile));
    handle
}

/// A 10 m box zone at the origin on zone layer 1 that applies `profile`.
fn spawn_zone(world: &mut World, profile: ZoneProfile, weight: f32) {
    let zone = world.spawn();
    world.add_component(
        zone,
        Zone3D {
            shape: ZoneShape3D::Box,
            box_size: Vec3::splat(10.0),
            weight,
            layers: 1,
            profile: loaded(profile),
            ..Zone3D::default()
        },
    );
    world.add_component(
        zone,
        GlobalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
}

/// Build the views that follow as a camera at `point` on zone `layers`.
fn view_at(world: &mut World, point: ZonePoint, layers: u32) {
    world.insert_resource(CurrentRenderZones { point, layers });
}

/// A zone look that dims the bloom, greys the image and steepens the tone
/// curve.
fn dim_grey_look() -> ZoneProfile {
    ZoneProfile::new()
        .with(BloomOverride {
            threshold: ZoneValue::set(2.0),
            intensity: ZoneValue::set(0.0),
            ..BloomOverride::default()
        })
        .with(ColorGradingOverride {
            saturation: ZoneValue::set(0.0),
            ..ColorGradingOverride::default()
        })
        .with(TonemapOverride {
            contrast: ZoneValue::set(2.0),
        })
}

#[test]
fn zones_blend_the_look_of_the_views_in_them_by_weight() {
    let mut world = zoned_world();
    spawn_zone(&mut world, dim_grey_look(), 0.5);
    let bloom = BloomFeature::new();
    let grading = ColorGradingFeature::new();
    let tonemap = TonemapFeature::new();

    // Half way from the renderer's settings to the zone's.
    view_at(&mut world, ZonePoint::Point3D(Vec3::new(1.0, 2.0, 3.0)), 1);
    let view_bloom = bloom.view_config(&world);
    assert_eq!(view_bloom.threshold, 1.5);
    assert_eq!(view_bloom.intensity, 0.4);
    assert_eq!(view_bloom.scatter, 0.7, "a parameter it leaves alone");
    assert_eq!(view_bloom.max_iterations, 4, "a cost the renderer keeps");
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

#[test]
fn a_global_2d_zone_tunes_the_views_of_2d_cameras_only() {
    let mut world = zoned_world();
    let zone = world.spawn();
    world.add_component(
        zone,
        Zone2D {
            profile: loaded(ZoneProfile::new().with(TonemapOverride {
                contrast: ZoneValue::set(0.5),
            })),
            ..Zone2D::default()
        },
    );
    let tonemap = TonemapFeature::new();

    view_at(&mut world, ZonePoint::Point2D(Vec2::new(-40.0, 7.0)), 1);
    assert_eq!(tonemap.view_config(&world).contrast, 0.5);
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 1);
    assert_eq!(tonemap.view_config(&world).contrast, 1.0);
}

const HDR: acacia_gpu::TextureFormat = acacia_gpu::TextureFormat::Rgba16Float;

/// The passes that run when `features` build a view of `world` between a
/// lighting pass and the presentation of `ldr`, in order.
fn passes_that_run(world: &World, features: &[&dyn RenderFeature]) -> Vec<String> {
    let mut graph = RenderGraph::new(64, 64);
    graph.add_pass("lighting", |b| b.write_color("hdr", HDR));
    for feature in features {
        feature.build(&mut graph, world);
    }
    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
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
fn plain_look() -> ZoneProfile {
    ZoneProfile::new()
        .with(BloomOverride {
            enabled: ZoneValue::set(false),
            ..BloomOverride::default()
        })
        .with(ColorGradingOverride {
            enabled: ZoneValue::set(false),
            ..ColorGradingOverride::default()
        })
}

#[test]
fn a_zone_switches_bloom_and_grading_off_once_it_reaches_half_weight() {
    let bloom = BloomFeature::new();
    let grading = ColorGradingFeature::new();
    let tonemap = TonemapFeature::new();
    let features: [&dyn RenderFeature; 3] = [&bloom, &grading, &tonemap];
    let mut world = zoned_world();
    spawn_zone(&mut world, plain_look(), 0.5);
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 1);

    assert_eq!(
        passes_that_run(&world, &features),
        ["lighting", "tonemap", "composite"]
    );

    let mut faint = zoned_world();
    spawn_zone(&mut faint, plain_look(), 0.25);
    view_at(&mut faint, ZonePoint::Point3D(Vec3::ZERO), 1);
    assert_eq!(
        passes_that_run(&faint, &features),
        [
            "lighting",
            "bloom_prefilter",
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
    let bloom = BloomFeature::with_config(BloomConfig {
        enabled: false,
        ..BloomConfig::default()
    });
    let grading = ColorGradingFeature::with_config(ColorGradingConfig {
        mode: ColorGradingMode::Off,
        ..ColorGradingConfig::default()
    });
    let tonemap = TonemapFeature::new();
    let mut world = zoned_world();
    let switched_on = ZoneProfile::new()
        .with(BloomOverride {
            enabled: ZoneValue::set(true),
            ..BloomOverride::default()
        })
        .with(ColorGradingOverride {
            enabled: ZoneValue::set(true),
            ..ColorGradingOverride::default()
        });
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
    register_zone_overrides(&mut world);
    let registry = world.resource::<ZoneOverrideRegistry>();

    let bloom = registry.parameters::<BloomOverride>().expect("registered");
    assert_eq!(
        bloom.iter().collect::<Vec<_>>(),
        [
            ("enabled", ZoneBlend::Step),
            ("threshold", ZoneBlend::Lerp),
            ("intensity", ZoneBlend::Lerp),
            ("scatter", ZoneBlend::Lerp),
        ]
    );
    let grading = registry
        .parameters::<ColorGradingOverride>()
        .expect("registered");
    assert_eq!(
        grading.iter().collect::<Vec<_>>(),
        [
            ("enabled", ZoneBlend::Step),
            ("post_exposure", ZoneBlend::Lerp),
            ("contrast", ZoneBlend::Lerp),
            ("saturation", ZoneBlend::Lerp),
            ("temperature", ZoneBlend::Lerp),
            ("tint", ZoneBlend::Lerp),
        ]
    );
    let tonemap = registry
        .parameters::<TonemapOverride>()
        .expect("registered");
    assert_eq!(
        tonemap.iter().collect::<Vec<_>>(),
        [("contrast", ZoneBlend::Lerp)]
    );

    assert_eq!(BloomOverride::TYPE_NAME, "acacia.post.Bloom");
    assert_eq!(ColorGradingOverride::TYPE_NAME, "acacia.post.ColorGrading");
    assert_eq!(TonemapOverride::TYPE_NAME, "acacia.post.Tonemap");
    assert_eq!(
        BloomOverride::default(),
        BloomOverride::inherit(&BloomConfig::default())
    );
    assert_eq!(
        ColorGradingOverride::default(),
        ColorGradingOverride::inherit(&ColorGradingConfig::default())
    );
    assert_eq!(
        TonemapOverride::default(),
        TonemapOverride::inherit(&TonemapConfig::default())
    );
}

#[cfg(feature = "post3d")]
mod camera;

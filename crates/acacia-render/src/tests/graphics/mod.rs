use std::collections::HashMap;

use acacia_app::SettingsProvider;
use acacia_core::AssetId;
use acacia_loader::{BakedQualityLevel, RendererManifest};

use super::*;
use crate::config::assemble_renderers;
use crate::settings::AcaciaRenderQualityLevel;

/// Pipeline settings drawing at scale 0.8 with 2 samples, and one quality
/// level that draws at scale 0.25.
fn pipeline_settings() -> AcaciaRenderPipelineAsset {
    AcaciaRenderPipelineAsset {
        render_target: RenderTargetConfig {
            render_scale: Some(0.8),
            sample_count: Some(2),
            ..RenderTargetConfig::default()
        },
        quality_levels: vec![AcaciaRenderQualityLevel::new().with_render_scale(0.25)],
        ..AcaciaRenderPipelineAsset::default()
    }
}

fn target(world: &World) -> RenderTargetSettings {
    *world.resource::<RenderTargetSettings>()
}

fn set_graphics(world: &mut World, set: impl FnOnce(&mut Graphics)) {
    set(&mut world.resource_mut::<Graphics>());
}

#[test]
fn new_options_leave_the_frame_as_its_settings_draw_it() {
    let graphics = Graphics::default();

    assert_eq!(graphics.render_scale(), None);
    assert_eq!(graphics.msaa_sample_count(), None);
    assert_eq!(graphics.brightness(), 1.0);
    let config = RenderTargetConfig {
        render_scale: Some(0.8),
        sample_count: Some(2),
        ..RenderTargetConfig::default()
    };
    assert_eq!(graphics.render_target_over(config.clone()), config);
}

#[test]
fn a_set_option_replaces_the_value_of_the_settings() {
    let mut graphics = Graphics::default();
    graphics.set_render_scale(Some(0.5)).unwrap();
    graphics.set_msaa_sample_count(Some(MsaaSampleCount::Eight));
    graphics.set_brightness(1.4).unwrap();

    assert_eq!(graphics.render_scale(), Some(0.5));
    assert_eq!(graphics.msaa_sample_count(), Some(MsaaSampleCount::Eight));
    assert_eq!(graphics.brightness(), 1.4);
    let config = RenderTargetConfig {
        render_scale: Some(0.8),
        sample_count: Some(2),
        ..RenderTargetConfig::default()
    };
    assert_eq!(
        graphics.render_target_over(config.clone()),
        RenderTargetConfig {
            render_scale: Some(0.5),
            sample_count: Some(8),
            ..config
        }
    );
    for (count, samples) in [
        (MsaaSampleCount::One, 1),
        (MsaaSampleCount::Two, 2),
        (MsaaSampleCount::Four, 4),
        (MsaaSampleCount::Eight, 8),
    ] {
        graphics.set_msaa_sample_count(Some(count));
        assert_eq!(
            graphics.render_target_over(RenderTargetConfig::default()).sample_count,
            Some(samples)
        );
    }

    graphics.set_render_scale(None).unwrap();
    graphics.set_msaa_sample_count(None);
    assert_eq!(
        graphics.render_target_over(RenderTargetConfig::default()),
        RenderTargetConfig::default()
    );
}

#[test]
fn a_scale_or_brightness_not_above_zero_is_refused_and_changes_nothing() {
    let mut graphics = Graphics::default();
    graphics.set_render_scale(Some(0.5)).unwrap();
    graphics.set_brightness(0.7).unwrap();

    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let GraphicsError::InvalidRenderScale { render_scale } = graphics.set_render_scale(Some(scale)).unwrap_err()
        else {
            panic!("{scale} is refused as a render scale");
        };
        assert_eq!(render_scale.to_bits(), scale.to_bits());
        assert_eq!(graphics.render_scale(), Some(0.5), "{scale}");
    }
    for brightness in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let GraphicsError::InvalidBrightness { brightness: refused } = graphics.set_brightness(brightness).unwrap_err()
        else {
            panic!("{brightness} is refused as a brightness");
        };
        assert_eq!(refused.to_bits(), brightness.to_bits());
        assert_eq!(graphics.brightness(), 0.7, "{brightness}");
    }
    assert_eq!(
        check_set_render_scale(&graphics, Some(f32::MIN_POSITIVE)),
        Ok(Some(f32::MIN_POSITIVE))
    );
    assert_eq!(
        check_set_brightness(&graphics, f32::MIN_POSITIVE),
        Ok(f32::MIN_POSITIVE)
    );
}

#[test]
fn changed_options_rebuild_the_render_target_from_the_settings() {
    let mut world = World::new();
    world.insert_resource(Graphics::default());
    let apply = pipeline_settings().prepare_apply(&world).unwrap();
    apply(&mut world);
    assert_eq!(target(&world).render_scale, 0.8);

    set_graphics(&mut world, |graphics| graphics.set_render_scale(Some(0.5)).unwrap());
    apply_graphics_options(&mut world);
    assert_eq!(target(&world).render_scale, 0.5);
    assert_eq!(target(&world).sample_count, 2);

    set_graphics(&mut world, |graphics| {
        graphics.set_msaa_sample_count(Some(MsaaSampleCount::Four))
    });
    apply_graphics_options(&mut world);
    assert_eq!(target(&world).render_scale, 0.5);
    assert_eq!(target(&world).sample_count, 4);

    set_graphics(&mut world, |graphics| {
        graphics.set_render_scale(None).unwrap();
        graphics.set_msaa_sample_count(None);
    });
    apply_graphics_options(&mut world);
    assert_eq!(target(&world).render_scale, 0.8);
    assert_eq!(target(&world).sample_count, 2);
}

#[test]
fn unchanged_options_leave_the_render_target_alone() {
    let mut world = World::new();
    world.insert_resource(Graphics::default());
    let installed = RenderTargetSettings {
        render_scale: 0.3,
        sample_count: 8,
        ..RenderTargetSettings::default()
    };
    world.insert_resource(installed);

    apply_graphics_options(&mut world);
    assert_eq!(target(&world), installed);

    set_graphics(&mut world, |graphics| graphics.set_brightness(2.0).unwrap());
    apply_graphics_options(&mut world);
    assert_eq!(target(&world), installed, "brightness is not a render target option");

    set_graphics(&mut world, |graphics| graphics.set_render_scale(Some(0.6)).unwrap());
    apply_graphics_options(&mut world);
    assert_eq!(
        target(&world).render_scale,
        0.6,
        "without settings the defaults are the base"
    );
    assert_eq!(target(&world).sample_count, 1);
    world.insert_resource(installed);
    apply_graphics_options(&mut world);
    assert_eq!(target(&world), installed, "options applied once are not applied again");
}

#[test]
fn a_world_without_options_keeps_its_render_target() {
    let mut world = World::new();
    let installed = RenderTargetSettings {
        render_scale: 0.3,
        ..RenderTargetSettings::default()
    };
    world.insert_resource(installed);

    apply_graphics_options(&mut world);

    assert_eq!(target(&world), installed);
}

#[test]
fn options_hold_at_every_quality_level_the_cameras_draw_at() {
    let at_level = |level: Option<usize>| {
        let mut world = World::new();
        let mut graphics = Graphics::default();
        graphics.set_msaa_sample_count(Some(MsaaSampleCount::Four));
        world.insert_resource(graphics);
        let mut renderers = CameraRenderers::default();
        let manifest = RendererManifest {
            quality_levels: vec![BakedQualityLevel::default()],
            ..RendererManifest::default()
        };
        renderers.assembled_at(manifest, level, HashMap::<AssetId, AssetId>::new());
        world.insert_resource(renderers);
        let apply = pipeline_settings().prepare_apply(&world).unwrap();
        apply(&mut world);
        target(&world)
    };

    let base = at_level(None);
    assert_eq!((base.render_scale, base.sample_count), (0.8, 4));
    let level = at_level(Some(0));
    assert_eq!((level.render_scale, level.sample_count), (0.25, 4));
}

#[test]
fn assembling_at_a_quality_level_keeps_the_options() {
    let mut world = World::new();
    let mut graphics = Graphics::default();
    graphics.set_render_scale(Some(0.5)).unwrap();
    world.insert_resource(graphics);
    world.insert_resource(pipeline_settings());
    let manifest = RendererManifest {
        quality_levels: vec![BakedQualityLevel::default()],
        ..RendererManifest::default()
    };
    assemble_renderers(&mut world, &manifest).unwrap();

    assert_eq!(world.resource::<CameraRenderers>().assembled_quality_level(), Some(0));
    assert_eq!(target(&world).render_scale, 0.5, "the level's own scale is 0.25");
    assert_eq!(target(&world).sample_count, 2);
}

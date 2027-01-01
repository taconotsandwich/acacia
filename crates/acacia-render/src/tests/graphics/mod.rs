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

#[test]
fn graphics_device_limits_from_rhi_copies_every_curated_field() {
    let raw = acacia_rhi::GraphicsLimits {
        max_texture_dimension_1d: 101,
        max_texture_dimension_2d: 102,
        max_texture_dimension_3d: 103,
        max_texture_array_layers: 104,
        max_bind_groups: 105,
        max_bindings_per_bind_group: 106,
        max_sampled_textures_per_shader_stage: 107,
        max_samplers_per_shader_stage: 108,
        max_storage_buffers_per_shader_stage: 109,
        max_storage_textures_per_shader_stage: 110,
        max_uniform_buffers_per_shader_stage: 111,
        max_uniform_buffer_binding_size: 112,
        max_storage_buffer_binding_size: 113,
        min_uniform_buffer_offset_alignment: 114,
        min_storage_buffer_offset_alignment: 115,
        max_buffer_size: 116,
        max_vertex_buffers: 117,
        max_vertex_attributes: 118,
        max_vertex_buffer_array_stride: 119,
        max_color_attachments: 120,
        max_compute_workgroup_storage_size: 121,
        max_compute_workgroup_size: [122, 123, 124],
        max_compute_invocations_per_workgroup: 125,
        max_compute_workgroups_per_dimension: 126,
        ..acacia_rhi::GraphicsLimits::default()
    };
    assert_eq!(
        graphics_device_limits_from_rhi(&raw),
        GraphicsDeviceLimits {
            max_texture_dimension_1d: 101,
            max_texture_dimension_2d: 102,
            max_texture_dimension_3d: 103,
            max_texture_array_layers: 104,
            max_bind_groups: 105,
            max_bindings_per_bind_group: 106,
            max_sampled_textures_per_shader_stage: 107,
            max_samplers_per_shader_stage: 108,
            max_storage_buffers_per_shader_stage: 109,
            max_storage_textures_per_shader_stage: 110,
            max_uniform_buffers_per_shader_stage: 111,
            max_uniform_buffer_binding_size: 112,
            max_storage_buffer_binding_size: 113,
            min_uniform_buffer_offset_alignment: 114,
            min_storage_buffer_offset_alignment: 115,
            max_buffer_size: 116,
            max_vertex_buffers: 117,
            max_vertex_attributes: 118,
            max_vertex_buffer_array_stride: 119,
            max_color_attachments: 120,
            max_compute_workgroup_storage_size: 121,
            max_compute_workgroup_size_x: 122,
            max_compute_workgroup_size_y: 123,
            max_compute_workgroup_size_z: 124,
            max_compute_invocations_per_workgroup: 125,
            max_compute_workgroups_per_dimension: 126,
        }
    );
}

#[test]
fn msaa_sample_count_from_u32_maps_only_valid_counts() {
    assert_eq!(msaa_sample_count_from_u32(1), Some(MsaaSampleCount::One));
    assert_eq!(msaa_sample_count_from_u32(2), Some(MsaaSampleCount::Two));
    assert_eq!(msaa_sample_count_from_u32(4), Some(MsaaSampleCount::Four));
    assert_eq!(msaa_sample_count_from_u32(8), Some(MsaaSampleCount::Eight));
    for invalid in [0, 3, 5, 16, u32::MAX] {
        assert_eq!(msaa_sample_count_from_u32(invalid), None, "{invalid}");
    }
}

#[test]
fn lowered_sample_count_updates_active_target_while_graphics_keeps_request() {
    use acacia_rhi::{GraphicsCapabilities, TextureFormatCapabilities, TextureFormatFeatures, TextureUsages};

    let mut world = World::new();
    let mut graphics = Graphics::default();
    graphics.set_msaa_sample_count(Some(MsaaSampleCount::Eight));
    world.insert_resource(graphics);
    apply_graphics_options(&mut world);
    assert_eq!(target(&world).sample_count, 8);

    let formats = [
        target(&world).hdr_format,
        target(&world).ldr_format,
        target(&world).depth_format,
    ];
    let capabilities = GraphicsCapabilities {
        formats: formats
            .into_iter()
            .map(|format| TextureFormatCapabilities {
                format,
                allowed_usages: TextureUsages::RENDER_ATTACHMENT,
                features: TextureFormatFeatures::MULTISAMPLE_X2 | TextureFormatFeatures::MULTISAMPLE_X4,
            })
            .collect(),
        ..GraphicsCapabilities::webgpu()
    };
    let fitted = target(&world).supported_by(&capabilities, &[]);
    world.insert_resource(fitted);

    assert_eq!(
        msaa_sample_count_from_u32(target(&world).sample_count),
        Some(MsaaSampleCount::Four)
    );
    assert_eq!(
        world.resource::<Graphics>().msaa_sample_count(),
        Some(MsaaSampleCount::Eight)
    );
}

#[test]
fn error_codes_are_the_places_of_the_csharp_enum() {
    let errors = [
        GraphicsError::InvalidRenderScale { render_scale: 0.0 },
        GraphicsError::InvalidBrightness { brightness: -1.0 },
        GraphicsError::NilBlitSource,
        GraphicsError::SameBlitTarget,
        GraphicsError::StaleBlitSource,
        GraphicsError::StaleBlitDestination,
        GraphicsError::BlitAssetNotLoaded,
        GraphicsError::UnsupportedBlitTexture,
        GraphicsError::MissingResource("GraphicsBlitQueue"),
        GraphicsError::GpuUnavailable,
        GraphicsError::RenderersNotAssembled,
        GraphicsError::UnknownQualityLevel { level: 1, count: 1 },
    ];
    assert_eq!(
        errors.map(crate::engine::graphics_error_code),
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
    );
}

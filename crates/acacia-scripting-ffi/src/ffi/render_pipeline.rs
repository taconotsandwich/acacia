use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, SamplerCache, TextureFormat, TextureStore,
};
use acacia_material::{
    CompositeFeature, DecalFeature, DefaultMaterialBindGroups, DeferredLightingFeature,
    ForwardPlusConfig, ForwardPlusLightingFeature, GBufferFeature, MaterialBindGroupStore,
    OpaqueUnlitFeature, ShadowDepthPipelineRes, ShadowFeature, SkyboxFeature, TonemapConfig,
    TonemapFeature, TransparentFeature,
};
use acacia_post::{
    AntiAliasingConfig, AntiAliasingFeature, AntiAliasingMode, BloomConfig, BloomFeature,
    ColorGradingConfig, ColorGradingFeature, ColorGradingMode, DepthCopyFeature, HiZBuildFeature,
    HiZConfig, SsaoConfig, SsaoFeature, SsrConfig, SsrFeature, VolumetricConfig, VolumetricFeature,
};
use acacia_render::shadow::{ShadowConfig, ShadowQuality, ShadowUniformBuffer};
use acacia_render::{
    IndirectDrawBuffer, IndirectDrawConfig, PipelineConfig, RenderFeature, RenderPipeline,
    RenderTargetConfig, RenderTargetSettings,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;
use acacia_ui_paint::{UiOverlayFeature, UiScreenCameraFeature, UiWorldSpaceFeature};

fn builtin_feature(id: &str, settings: &toml::Table) -> Result<Box<dyn RenderFeature>, String> {
    match id {
        "acacia::shadow_csm" => Ok(Box::new(ShadowFeature)),
        "acacia::forward_plus_lighting" => Ok(Box::new(ForwardPlusLightingFeature::with_config(
            ForwardPlusConfig {
                tile_size: setting_u32_at_least(settings, "tile_size", 16, 1)?,
                cluster_count_z: setting_u32_at_least(settings, "cluster_count_z", 24, 1)?,
                max_lights_per_cluster: setting_u32_at_least(
                    settings,
                    "max_lights_per_cluster",
                    64,
                    1,
                )?,
            },
        ))),
        "acacia::opaque_unlit" => Ok(Box::new(OpaqueUnlitFeature)),
        "acacia::transparent" => Ok(Box::new(TransparentFeature)),
        "acacia::gbuffer" => Ok(Box::new(GBufferFeature)),
        "acacia::depth_copy" => Ok(Box::new(DepthCopyFeature)),
        "acacia::decals" => Ok(Box::new(DecalFeature)),
        "acacia::ssao" => Ok(Box::new(SsaoFeature::with_config(SsaoConfig {
            radius: setting_f32(settings, "radius", SsaoConfig::default().radius)?,
            bias: setting_f32(settings, "bias", SsaoConfig::default().bias)?,
            sample_count: setting_u32(
                settings,
                "sample_count",
                SsaoConfig::default().sample_count,
            )?,
            enabled: true,
            history_weight: setting_f32(
                settings,
                "history_weight",
                SsaoConfig::default().history_weight,
            )?,
        }))),
        "acacia::deferred_lighting" => Ok(Box::new(DeferredLightingFeature)),
        "acacia::skybox" => Ok(Box::new(SkyboxFeature)),
        "acacia::hiz_build" => Ok(Box::new(HiZBuildFeature::with_config(HiZConfig {
            max_mip_levels: setting_u32(
                settings,
                "max_mip_levels",
                HiZConfig::default().max_mip_levels,
            )?,
        }))),
        "acacia::ssr" => Ok(Box::new(SsrFeature::with_config(SsrConfig {
            max_steps: setting_u32(settings, "max_steps", SsrConfig::default().max_steps)?,
            thickness: setting_f32(settings, "thickness", SsrConfig::default().thickness)?,
            max_distance: setting_f32(settings, "max_distance", SsrConfig::default().max_distance)?,
            enabled: true,
            history_weight: setting_f32(
                settings,
                "history_weight",
                SsrConfig::default().history_weight,
            )?,
        }))),
        "acacia::volumetric" => {
            let defaults = VolumetricConfig::default();
            Ok(Box::new(VolumetricFeature::with_config(VolumetricConfig {
                grid_size: glam::UVec3::new(
                    setting_u32(settings, "grid_size_x", defaults.grid_size.x)?,
                    setting_u32(settings, "grid_size_y", defaults.grid_size.y)?,
                    setting_u32(settings, "grid_size_z", defaults.grid_size.z)?,
                ),
                density: setting_f32(settings, "density", defaults.density)?,
                scattering: setting_f32(settings, "scattering", defaults.scattering)?,
                absorption: setting_f32(settings, "absorption", defaults.absorption)?,
                enabled: true,
            })))
        }
        "acacia::bloom" => Ok(Box::new(BloomFeature::with_config(BloomConfig {
            enabled: true,
            threshold: setting_non_negative_f32(
                settings,
                "threshold",
                BloomConfig::default().threshold,
            )?,
            intensity: setting_non_negative_f32(
                settings,
                "intensity",
                BloomConfig::default().intensity,
            )?,
            scatter: setting_f32_in_range(
                settings,
                "scatter",
                BloomConfig::default().scatter,
                0.0,
                1.0,
            )?,
            max_iterations: setting_u32_at_least(
                settings,
                "max_iterations",
                BloomConfig::default().max_iterations,
                1,
            )?,
        }))),
        "acacia::color_grading" => {
            let defaults = ColorGradingConfig::default();
            Ok(Box::new(ColorGradingFeature::with_config(
                ColorGradingConfig {
                    mode: color_grading_mode_from_settings(settings)?,
                    post_exposure: setting_f32(settings, "post_exposure", defaults.post_exposure)?,
                    contrast: setting_f32(settings, "contrast", defaults.contrast)?,
                    saturation: setting_f32(settings, "saturation", defaults.saturation)?,
                    temperature: setting_f32(settings, "temperature", defaults.temperature)?,
                    tint: setting_f32(settings, "tint", defaults.tint)?,
                },
            )))
        }
        "acacia::tonemap" => Ok(Box::new(TonemapFeature::with_config(TonemapConfig {
            exposure: setting_non_negative_f32(
                settings,
                "exposure",
                TonemapConfig::default().exposure,
            )?,
            contrast: setting_non_negative_f32(
                settings,
                "contrast",
                TonemapConfig::default().contrast,
            )?,
        }))),
        "acacia::anti_aliasing" => {
            let defaults = AntiAliasingConfig::default();
            Ok(Box::new(AntiAliasingFeature::with_config(
                AntiAliasingConfig {
                    mode: anti_aliasing_mode_from_settings(settings)?,
                    quality: setting_u32(settings, "quality", defaults.quality)?,
                    sharpness: setting_non_negative_f32(settings, "sharpness", defaults.sharpness)?,
                },
            )))
        }
        "acacia::ui_overlay" => Ok(Box::new(UiOverlayFeature)),
        "acacia::ui_screen_camera" => Ok(Box::new(UiScreenCameraFeature)),
        "acacia::ui_world_space" => Ok(Box::new(UiWorldSpaceFeature)),
        "acacia::composite" => Ok(Box::new(CompositeFeature)),
        "acacia::gpu_cull" => Ok(Box::new(acacia_render::GpuCullFeature {
            max_instances: setting_u32(
                settings,
                "max_instances",
                acacia_render::GpuCullFeature::default().max_instances,
            )?,
            hiz_enabled: setting_bool(
                settings,
                "occlusion_culling",
                acacia_render::GpuCullFeature::default().hiz_enabled,
            )?,
            // Multi-batch GPU-driven draw (spec #5) is wired through code paths
            // that build the unified mesh + per-batch args directly, not via the
            // scripting feature-registry settings; default to the single-batch
            // variant here.
            ..Default::default()
        })),
        "acacia::indirect_draw" => Ok(Box::new(acacia_render::IndirectDrawFeature::with_config(
            indirect_draw_config_from_settings(settings)?,
        ))),
        _ => Err(format!("unknown render feature ID: \"{id}\"")),
    }
}

fn is_initial_native_feature(id: &str) -> bool {
    matches!(
        id,
        "acacia::shadow_csm"
            | "acacia::forward_plus_lighting"
            | "acacia::opaque_unlit"
            | "acacia::transparent"
            | "acacia::gbuffer"
            | "acacia::depth_copy"
            | "acacia::decals"
            | "acacia::ssao"
            | "acacia::deferred_lighting"
            | "acacia::skybox"
            | "acacia::bloom"
            | "acacia::color_grading"
            | "acacia::anti_aliasing"
            | "acacia::tonemap"
            | "acacia::ui_overlay"
            | "acacia::ui_screen_camera"
            | "acacia::ui_world_space"
            | "acacia::composite"
            | "acacia::indirect_draw"
    )
}

fn is_unsupported_feature(id: &str) -> bool {
    matches!(
        id,
        "acacia::hiz_build"
            | "acacia::ssr"
            | "acacia::volumetric"
            | "acacia::gpu_cull"
            | "acacia::skinned_meshes"
    )
}

fn setting_u32(settings: &toml::Table, key: &str, default: u32) -> Result<u32, String> {
    let Some(value) = settings.get(key) else {
        return Ok(default);
    };

    let Some(value) = value.as_integer() else {
        return Err(format!("setting \"{key}\" must be an unsigned integer"));
    };
    if !(0..=i64::from(u32::MAX)).contains(&value) {
        return Err(format!("setting \"{key}\" is outside the u32 range"));
    }
    Ok(value as u32)
}

fn setting_f32(settings: &toml::Table, key: &str, default: f32) -> Result<f32, String> {
    let Some(value) = settings.get(key) else {
        return Ok(default);
    };

    if let Some(value) = value.as_float() {
        return Ok(value as f32);
    }
    if let Some(value) = value.as_integer() {
        return Ok(value as f32);
    }
    Err(format!("setting \"{key}\" must be a number"))
}

fn setting_bool(settings: &toml::Table, key: &str, default: bool) -> Result<bool, String> {
    let Some(value) = settings.get(key) else {
        return Ok(default);
    };

    value
        .as_bool()
        .ok_or_else(|| format!("setting \"{key}\" must be a boolean"))
}

fn color_grading_mode_from_settings(settings: &toml::Table) -> Result<ColorGradingMode, String> {
    match setting_u32(settings, "mode", 1)? {
        0 => Ok(ColorGradingMode::Off),
        1 => Ok(ColorGradingMode::Simple),
        2 => Err(
            "setting \"mode\" uses LUT color grading, which is not supported in ARP v1".to_string(),
        ),
        value => Err(format!(
            "setting \"mode\" must be 0 (Off) or 1 (Simple); got unsupported value {value}"
        )),
    }
}

fn anti_aliasing_mode_from_settings(settings: &toml::Table) -> Result<AntiAliasingMode, String> {
    match setting_u32(settings, "mode", 1)? {
        0 => Ok(AntiAliasingMode::None),
        1 => Ok(AntiAliasingMode::Fxaa),
        2 => Err("setting \"mode\" uses SMAA, which is not supported in ARP v1".to_string()),
        3 => Err("setting \"mode\" uses TAA, which is not supported in ARP v1".to_string()),
        value => Err(format!(
            "setting \"mode\" must be 0 (None) or 1 (Fxaa); got unsupported value {value}"
        )),
    }
}

fn setting_u32_at_least(
    settings: &toml::Table,
    key: &str,
    default: u32,
    min: u32,
) -> Result<u32, String> {
    let value = setting_u32(settings, key, default)?;
    if value < min {
        return Err(format!("setting \"{key}\" must be at least {min}"));
    }
    Ok(value)
}

fn setting_u32_in_range(
    settings: &toml::Table,
    key: &str,
    default: u32,
    min: u32,
    max: u32,
) -> Result<u32, String> {
    let value = setting_u32(settings, key, default)?;
    if value < min || value > max {
        return Err(format!("setting \"{key}\" must be between {min} and {max}"));
    }
    Ok(value)
}

fn setting_positive_f32(settings: &toml::Table, key: &str, default: f32) -> Result<f32, String> {
    let value = setting_f32(settings, key, default)?;
    if value <= 0.0 {
        return Err(format!("setting \"{key}\" must be greater than zero"));
    }
    Ok(value)
}

fn setting_non_negative_f32(
    settings: &toml::Table,
    key: &str,
    default: f32,
) -> Result<f32, String> {
    let value = setting_f32(settings, key, default)?;
    if value < 0.0 {
        return Err(format!("setting \"{key}\" must be non-negative"));
    }
    Ok(value)
}

fn setting_f32_in_range(
    settings: &toml::Table,
    key: &str,
    default: f32,
    min: f32,
    max: f32,
) -> Result<f32, String> {
    let value = setting_f32(settings, key, default)?;
    if value < min || value > max {
        return Err(format!("setting \"{key}\" must be between {min} and {max}"));
    }
    Ok(value)
}

struct BuiltPipeline {
    pipeline: RenderPipeline,
    shadow_config: Option<ShadowConfig>,
    indirect_draw_config: Option<IndirectDrawConfig>,
    target_settings: RenderTargetSettings,
}

fn indirect_draw_config_from_settings(
    settings: &toml::Table,
) -> Result<IndirectDrawConfig, String> {
    Ok(IndirectDrawConfig {
        max_draws: setting_u32_at_least(
            settings,
            "max_draws",
            IndirectDrawConfig::default().max_draws,
            1,
        )?,
        compact_draws: setting_bool(
            settings,
            "compact_draws",
            IndirectDrawConfig::default().compact_draws,
        )?,
    })
}

fn shadow_config_from_settings(settings: &toml::Table) -> Result<ShadowConfig, String> {
    let quality = shadow_quality_from_settings(settings)?;
    let defaults = shadow_quality_defaults(quality);
    Ok(ShadowConfig {
        quality,
        cascade_count: setting_u32_in_range(
            settings,
            "cascade_count",
            defaults.cascade_count,
            1,
            acacia_render::shadow::MAX_CASCADES as u32,
        )?,
        atlas_size: setting_u32_at_least(settings, "atlas_size", defaults.atlas_size, 1)?,
        max_distance: setting_positive_f32(settings, "max_distance", defaults.max_distance)?,
        depth_bias: setting_non_negative_f32(settings, "depth_bias", defaults.depth_bias)?,
        slope_bias: setting_non_negative_f32(settings, "slope_bias", defaults.slope_bias)?,
        normal_bias: setting_non_negative_f32(settings, "normal_bias", defaults.normal_bias)?,
        filter_radius: setting_u32(settings, "filter_radius", defaults.filter_radius)?.min(2),
        cascade_split_lambda: setting_f32_in_range(
            settings,
            "cascade_split_lambda",
            defaults.cascade_split_lambda,
            0.0,
            1.0,
        )?,
    })
}

fn shadow_quality_from_settings(settings: &toml::Table) -> Result<ShadowQuality, String> {
    match setting_u32(settings, "quality", 1)? {
        0 => Ok(ShadowQuality::Low),
        1 => Ok(ShadowQuality::Medium),
        2 => Ok(ShadowQuality::High),
        3 => Ok(ShadowQuality::Ultra),
        value => Err(format!(
            "setting \"quality\" must be 0 (Low), 1 (Medium), 2 (High), or 3 (Ultra), got {value}"
        )),
    }
}

fn shadow_quality_defaults(quality: ShadowQuality) -> ShadowConfig {
    let mut config = ShadowConfig {
        quality,
        ..ShadowConfig::default()
    };
    match quality {
        ShadowQuality::Low => {
            config.cascade_count = 1;
            config.atlas_size = 1024;
            config.max_distance = 250.0;
        }
        ShadowQuality::Medium => {}
        ShadowQuality::High => {
            config.cascade_count = 3;
            config.atlas_size = 4096;
            config.max_distance = 1500.0;
        }
        ShadowQuality::Ultra => {
            config.cascade_count = 4;
            config.atlas_size = 8192;
            config.max_distance = 2500.0;
        }
    }
    config
}

fn build_pipeline_from_config(config: &PipelineConfig) -> Result<BuiltPipeline, String> {
    let mut pipeline = RenderPipeline::new();
    let mut shadow_config = None;
    let mut indirect_draw_config = None;
    let target_settings = render_target_settings_from_config(&config.render_target)?;
    validate_initial_arp_order(config)?;
    for feature_config in &config.features {
        if !is_initial_native_feature(&feature_config.id) {
            if is_unsupported_feature(&feature_config.id) {
                if feature_config.enabled {
                    return Err(format!(
                        "render feature \"{}\" is not supported by ARP v1",
                        feature_config.id
                    ));
                }
                continue;
            }
            return Err(format!(
                "unknown render feature ID: \"{}\"",
                feature_config.id
            ));
        }

        if feature_config.id == "acacia::shadow_csm" {
            let config = shadow_config_from_settings(&feature_config.settings)?;
            if feature_config.enabled {
                shadow_config = Some(config);
            }
        }
        if feature_config.id == "acacia::indirect_draw" && feature_config.enabled {
            indirect_draw_config = Some(indirect_draw_config_from_settings(
                &feature_config.settings,
            )?);
        }

        let feature = builtin_feature(&feature_config.id, &feature_config.settings)?;
        pipeline.add_feature_enabled(feature, feature_config.enabled);
    }
    if let Err(errors) = pipeline.validate() {
        let message = errors
            .into_iter()
            .map(|error| error.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(format!("render pipeline validation failed: {message}"));
    }

    Ok(BuiltPipeline {
        pipeline,
        shadow_config,
        indirect_draw_config,
        target_settings,
    })
}

fn validate_initial_arp_order(config: &PipelineConfig) -> Result<(), String> {
    require_feature_before(config, "acacia::shadow_csm", "acacia::opaque_unlit")?;
    require_feature_before(
        config,
        "acacia::forward_plus_lighting",
        "acacia::opaque_unlit",
    )?;
    require_feature_before(config, "acacia::opaque_unlit", "acacia::skybox")?;
    require_feature_before(config, "acacia::opaque_unlit", "acacia::tonemap")?;
    require_feature_before(config, "acacia::skybox", "acacia::tonemap")?;
    require_feature_before(config, "acacia::opaque_unlit", "acacia::transparent")?;
    require_feature_before(config, "acacia::skybox", "acacia::transparent")?;
    require_feature_before(config, "acacia::transparent", "acacia::tonemap")?;
    require_feature_before(config, "acacia::tonemap", "acacia::ui_screen_camera")?;
    require_feature_before(config, "acacia::tonemap", "acacia::ui_overlay")?;
    require_feature_before(config, "acacia::ui_screen_camera", "acacia::composite")?;
    require_feature_before(config, "acacia::ui_overlay", "acacia::composite")?;
    require_feature_before(config, "acacia::tonemap", "acacia::composite")?;
    Ok(())
}

fn require_feature_before(
    config: &PipelineConfig,
    before: &str,
    after: &str,
) -> Result<(), String> {
    let before_index = config
        .features
        .iter()
        .position(|feature| feature.enabled && feature.id == before);
    let after_index = config
        .features
        .iter()
        .position(|feature| feature.enabled && feature.id == after);

    if let (Some(before_index), Some(after_index)) = (before_index, after_index) {
        if before_index > after_index {
            return Err(format!("{before} must be enabled before {after}"));
        }
    }

    Ok(())
}

fn render_target_settings_from_config(
    config: &RenderTargetConfig,
) -> Result<RenderTargetSettings, String> {
    let defaults = RenderTargetSettings::default();
    let render_scale = config.render_scale.unwrap_or(defaults.render_scale);
    if !render_scale.is_finite() || render_scale <= 0.0 {
        return Err("render_target.render_scale must be greater than zero".to_string());
    }

    Ok(RenderTargetSettings {
        render_scale,
        hdr_format: match config.hdr_format.as_deref() {
            Some(value) => parse_hdr_format(value)?,
            None => defaults.hdr_format,
        },
        ldr_format: match config.ldr_format.as_deref() {
            Some(value) => parse_ldr_format(value)?,
            None => defaults.ldr_format,
        },
        depth_format: match config.depth_format.as_deref() {
            Some(value) => parse_depth_format(value)?,
            None => defaults.depth_format,
        },
        sample_count: match config.sample_count {
            Some(value @ (1 | 2 | 4 | 8)) => value,
            None => 1,
            Some(value) => {
                return Err(format!(
                    "render_target.sample_count must be 1, 2, 4, or 8, got {value}"
                ));
            }
        },
    })
}

fn parse_hdr_format(value: &str) -> Result<TextureFormat, String> {
    match value {
        "rgba16_float" | "Rgba16Float" => Ok(TextureFormat::Rgba16Float),
        "rgba32_float" | "Rgba32Float" => Ok(TextureFormat::Rgba32Float),
        "rg11b10_ufloat" | "Rg11b10Ufloat" => Ok(TextureFormat::Rg11b10Ufloat),
        _ => Err(format!("unsupported render_target.hdr_format: \"{value}\"")),
    }
}

fn parse_ldr_format(value: &str) -> Result<TextureFormat, String> {
    match value {
        "rgba8_unorm_srgb" | "Rgba8UnormSrgb" => Ok(TextureFormat::Rgba8UnormSrgb),
        "bgra8_unorm_srgb" | "Bgra8UnormSrgb" => Ok(TextureFormat::Bgra8UnormSrgb),
        "rgba8_unorm" | "Rgba8Unorm" => Ok(TextureFormat::Rgba8Unorm),
        "bgra8_unorm" | "Bgra8Unorm" => Ok(TextureFormat::Bgra8Unorm),
        _ => Err(format!("unsupported render_target.ldr_format: \"{value}\"")),
    }
}

fn parse_depth_format(value: &str) -> Result<TextureFormat, String> {
    match value {
        "depth32_float" | "Depth32Float" => Ok(TextureFormat::Depth32Float),
        "depth24_plus" | "Depth24Plus" => Ok(TextureFormat::Depth24Plus),
        "depth24_plus_stencil8" | "Depth24PlusStencil8" => Ok(TextureFormat::Depth24PlusStencil8),
        _ => Err(format!(
            "unsupported render_target.depth_format: \"{value}\""
        )),
    }
}

fn rebuild_shadow_depth_pipeline(world: &mut World, shadow_config: &ShadowConfig) {
    let Some(model_bg_layout) = world
        .get_resource::<ShadowDepthPipelineRes>()
        .map(|pipeline| pipeline.model_bg_layout)
    else {
        return;
    };

    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
    {
        return;
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let bind_groups = world.remove_resource::<BindGroupStore>().unwrap();

    let shadow_depth_pipeline = ShadowDepthPipelineRes::new(
        &gpu,
        &mut buffers,
        &bind_groups,
        model_bg_layout,
        shadow_config,
    );

    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(bind_groups);
    let shadow_uniform_handle = shadow_depth_pipeline.shadow_uniform_buffer;
    world.insert_resource(shadow_depth_pipeline);
    world.insert_resource(ShadowUniformBuffer {
        buffer: shadow_uniform_handle,
    });
}

fn rebuild_material_pipeline_resources(world: &mut World, target_settings: &RenderTargetSettings) {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<SamplerCache>().is_none()
    {
        return;
    }

    let shadow_config = world
        .get_resource::<ShadowConfig>()
        .cloned()
        .unwrap_or_default();

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let mut samplers = world.remove_resource::<SamplerCache>().unwrap();

    let init = acacia_material::init_gpu_pipeline_resources(
        &gpu,
        &mut buffers,
        &mut textures,
        &mut bind_groups,
        &mut samplers,
        &shadow_config,
        target_settings,
    );
    let default_materials = DefaultMaterialBindGroups {
        unlit: init.default_material_bg,
        lit: init.default_lit_material_bg,
        pbr: init.default_pbr_material_bg,
        stylized: init.default_stylized_material_bg,
        unlit_layout: init.material_bg_layout,
        lit_layout: init.lit_material_bg_layout,
        pbr_layout: init.pbr_material_bg_layout,
        stylized_layout: init.stylized_material_bg_layout,
        model_layout: init.model_bg_layout,
        white_texture: init.white_fallback_texture,
        material_sampler: init.material_sampler,
    };

    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(textures);
    world.insert_resource(bind_groups);
    world.insert_resource(samplers);
    world.insert_resource(init.camera_ub);
    world.insert_resource(init.unlit_pipeline);
    world.insert_resource(init.lit_pipeline);
    world.insert_resource(init.fullscreen_pipeline);
    world.insert_resource(init.draw_lists);
    world.insert_resource(init.light_buffer);
    world.insert_resource(init.instance_gpu_buffer);
    world.insert_resource(init.pbr_pipeline);
    world.insert_resource(init.stylized_pipeline);
    world.insert_resource(init.deferred_lighting_pipeline);
    world.insert_resource(init.shadow_depth_pipeline);
    world.insert_resource(MaterialBindGroupStore::new());
    world.insert_resource(default_materials);
}

/// Get the number of features in the render pipeline.
#[no_mangle]
pub extern "C" fn acacia_render_pipeline_get_feature_count() -> i32 {
    with_world(|world| world.resource::<RenderPipeline>().feature_count() as i32).unwrap_or(0)
}

/// Read the feature ID string at `index` into a caller-provided buffer.
///
/// Returns bytes written on success. If `out_buf` is null or `buf_len` is too
/// small, returns the negated required size. Returns 0 if `index` is out of range.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_pipeline_get_feature_id(
    index: i32,
    out_buf: *mut u8,
    buf_len: i32,
) -> i32 {
    with_world(|world| {
        let pipeline = world.resource::<RenderPipeline>();
        let info = pipeline.feature_info();
        let idx = index as usize;
        if idx >= info.len() {
            return 0;
        }
        let bytes = info[idx].id.as_bytes();
        if out_buf.is_null() || (buf_len as usize) < bytes.len() {
            return -(bytes.len() as i32);
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
        }
        bytes.len() as i32
    })
    .unwrap_or(0)
}

/// Read the feature display name at `index` into a caller-provided buffer.
///
/// Same protocol as `acacia_render_pipeline_get_feature_id`.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_pipeline_get_feature_name(
    index: i32,
    out_buf: *mut u8,
    buf_len: i32,
) -> i32 {
    with_world(|world| {
        let pipeline = world.resource::<RenderPipeline>();
        let info = pipeline.feature_info();
        let idx = index as usize;
        if idx >= info.len() {
            return 0;
        }
        let bytes = info[idx].name.as_bytes();
        if out_buf.is_null() || (buf_len as usize) < bytes.len() {
            return -(bytes.len() as i32);
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
        }
        bytes.len() as i32
    })
    .unwrap_or(0)
}

/// Get whether the feature at `index` is enabled (1) or disabled (0).
#[no_mangle]
pub extern "C" fn acacia_render_pipeline_get_feature_enabled(index: i32) -> u8 {
    with_world(|world| {
        let pipeline = world.resource::<RenderPipeline>();
        let info = pipeline.feature_info();
        let idx = index as usize;
        if idx >= info.len() {
            return 0;
        }
        if info[idx].enabled {
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

/// Set a feature's enabled state by its stable ID string.
///
/// # Safety
///
/// `id_ptr` must point to `id_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_pipeline_set_feature_enabled(
    id_ptr: *const u8,
    id_len: i32,
    enabled: u8,
) -> StatusCode {
    if id_ptr.is_null() || id_len < 0 {
        set_last_error("invalid id pointer or length");
        return StatusCode::InvalidArgument;
    }
    let enabled = match enabled {
        0 => false,
        1 => true,
        _ => {
            set_last_error("enabled must be 0 or 1");
            return StatusCode::InvalidArgument;
        }
    };
    let id_str =
        match std::str::from_utf8(unsafe { std::slice::from_raw_parts(id_ptr, id_len as usize) }) {
            Ok(s) => s,
            Err(_) => {
                set_last_error("id is not valid UTF-8");
                return StatusCode::InvalidArgument;
            }
        };
    match with_world_mut(|world| {
        let changed = world
            .resource_mut::<RenderPipeline>()
            .set_feature_enabled(id_str, enabled);
        if changed {
            StatusCode::Ok
        } else {
            set_last_error(&format!("render feature \"{id_str}\" was not found"));
            StatusCode::InvalidArgument
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Replace the native render pipeline from a TOML `PipelineConfig`.
///
/// # Safety
///
/// `config_ptr` must point to `config_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_pipeline_apply_config(
    config_ptr: *const u8,
    config_len: i32,
) -> StatusCode {
    if config_ptr.is_null() || config_len < 0 {
        set_last_error("invalid render pipeline config pointer or length");
        return StatusCode::InvalidArgument;
    }

    let config_str = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(config_ptr, config_len as usize)
    }) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("render pipeline config is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let config = match PipelineConfig::from_toml(config_str) {
        Ok(config) => config,
        Err(err) => {
            set_last_error(&format!("invalid render pipeline config: {err}"));
            return StatusCode::InvalidArgument;
        }
    };

    let built = match build_pipeline_from_config(&config) {
        Ok(built) => built,
        Err(err) => {
            set_last_error(&err);
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        if let Some(shadow_config) = built.shadow_config {
            rebuild_shadow_depth_pipeline(world, &shadow_config);
            world.insert_resource(shadow_config);
        } else {
            world.remove_resource::<ShadowConfig>();
        }
        if let Some(indirect_config) = built.indirect_draw_config {
            if let Some(indirect) = world.get_resource_mut::<IndirectDrawBuffer>() {
                indirect.set_config(indirect_config);
            } else {
                world.insert_resource(IndirectDrawBuffer::with_config(indirect_config));
            }
        } else {
            world.remove_resource::<IndirectDrawBuffer>();
        }
        rebuild_material_pipeline_resources(world, &built.target_settings);
        world.insert_resource(built.target_settings);
        world.insert_resource(built.pipeline);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use acacia_render::{RenderFeature, RenderGraph, RenderPipeline};

    use super::*;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    struct TestFeature {
        id: &'static str,
        display_name: &'static str,
    }

    impl RenderFeature for TestFeature {
        fn id(&self) -> &'static str {
            self.id
        }
        fn name(&self) -> &str {
            self.display_name
        }
        fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
    }

    fn setup_empty() -> World {
        clear_world_ptr();
        let mut world = World::new();
        world.insert_resource(RenderPipeline::new());
        world
    }

    fn setup_populated() -> World {
        clear_world_ptr();
        let mut world = World::new();
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::opaque",
            display_name: "Opaque Pass",
        }));
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::tonemap",
            display_name: "Tonemapping",
        }));
        world.insert_resource(pipeline);
        world
    }

    fn feature_id(index: i32) -> String {
        let mut buf = [0u8; 128];
        let len = unsafe {
            acacia_render_pipeline_get_feature_id(index, buf.as_mut_ptr(), buf.len() as i32)
        };
        assert!(len > 0);
        std::str::from_utf8(&buf[..len as usize])
            .unwrap()
            .to_string()
    }

    #[test]
    fn count_empty_pipeline() {
        let mut world = setup_empty();
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 0);
        clear_world_ptr();
    }

    #[test]
    fn count_populated_pipeline() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
        clear_world_ptr();
    }

    #[test]
    fn get_id_valid_index() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);
        let mut buf = [0u8; 64];
        let len =
            unsafe { acacia_render_pipeline_get_feature_id(0, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 14);
        assert_eq!(&buf[..len as usize], b"acacia::opaque");
        clear_world_ptr();
    }

    #[test]
    fn get_id_buffer_too_small() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);
        let mut buf = [0u8; 2];
        let len =
            unsafe { acacia_render_pipeline_get_feature_id(0, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, -14);
        clear_world_ptr();
    }

    #[test]
    fn get_id_null_buffer() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);
        let len = unsafe { acacia_render_pipeline_get_feature_id(0, std::ptr::null_mut(), 0) };
        assert_eq!(len, -14);
        clear_world_ptr();
    }

    #[test]
    fn get_id_out_of_range() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);
        let mut buf = [0u8; 64];
        let len =
            unsafe { acacia_render_pipeline_get_feature_id(5, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 0);
        clear_world_ptr();
    }

    #[test]
    fn get_name_valid_index() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);
        let mut buf = [0u8; 64];
        let len = unsafe {
            acacia_render_pipeline_get_feature_name(0, buf.as_mut_ptr(), buf.len() as i32)
        };
        assert_eq!(&buf[..len as usize], b"Opaque Pass");
        clear_world_ptr();
    }

    #[test]
    fn get_enabled_default_true() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 1);
        clear_world_ptr();
    }

    #[test]
    fn set_and_get_enabled_round_trip() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);

        let id = b"acacia::opaque";
        let status =
            unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 0) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 0);

        let status =
            unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 1) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 1);

        let status =
            unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 2) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn set_unknown_id_returns_invalid_argument() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);

        let id = b"nonexistent";
        let status =
            unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 0) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn set_null_ptr_returns_invalid_argument() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);

        let status = unsafe { acacia_render_pipeline_set_feature_enabled(std::ptr::null(), 5, 0) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn all_getters_no_world_return_defaults() {
        clear_world_ptr();
        assert_eq!(acacia_render_pipeline_get_feature_count(), 0);
        let mut buf = [0u8; 64];
        let len =
            unsafe { acacia_render_pipeline_get_feature_id(0, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 0);
        let len = unsafe {
            acacia_render_pipeline_get_feature_name(0, buf.as_mut_ptr(), buf.len() as i32)
        };
        assert_eq!(len, 0);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 0);
    }

    #[test]
    fn set_no_world_returns_internal_error() {
        clear_world_ptr();
        let id = b"acacia::opaque";
        let status =
            unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 0) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn apply_config_replaces_pipeline_order_and_enabled_state() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::ui_overlay"
enabled = false

[[features]]
id = "acacia::composite"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 4);
        assert_eq!(feature_id(0), "acacia::opaque_unlit");
        assert_eq!(feature_id(1), "acacia::tonemap");
        assert_eq!(feature_id(2), "acacia::ui_overlay");
        assert_eq!(feature_id(3), "acacia::composite");
        assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 1);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(1), 1);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(2), 0);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(3), 1);

        clear_world_ptr();
    }

    #[test]
    fn apply_config_accepts_feature_settings() {
        let mut world = setup_empty();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::shadow_csm"
enabled = true
settings = { atlas_size = 2048, cascade_count = 2, max_distance = 250.0 }

[[features]]
id = "acacia::forward_plus_lighting"
enabled = true
settings = { tile_size = 16, cluster_count_z = 12, max_lights_per_cluster = 32 }

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
settings = { exposure = 1.25, contrast = 0.9 }

[[features]]
id = "acacia::composite"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 5);
        assert_eq!(feature_id(0), "acacia::shadow_csm");
        assert_eq!(feature_id(1), "acacia::forward_plus_lighting");
        assert_eq!(feature_id(2), "acacia::opaque_unlit");
        assert_eq!(feature_id(3), "acacia::tonemap");
        assert_eq!(feature_id(4), "acacia::composite");

        clear_world_ptr();
    }

    #[test]
    fn apply_config_accepts_native_post_feature_settings() {
        let mut world = setup_empty();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::bloom"
enabled = true
settings = { threshold = 1.25, intensity = 0.9, scatter = 0.35, max_iterations = 5 }

[[features]]
id = "acacia::color_grading"
enabled = true
settings = { mode = 1, post_exposure = 0.5, contrast = 1.1, saturation = 0.8, temperature = -0.2, tint = 0.1 }

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::anti_aliasing"
enabled = true
settings = { mode = 1, quality = 4, sharpness = 0.6 }

[[features]]
id = "acacia::composite"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 6);
        assert_eq!(feature_id(0), "acacia::opaque_unlit");
        assert_eq!(feature_id(1), "acacia::bloom");
        assert_eq!(feature_id(2), "acacia::color_grading");
        assert_eq!(feature_id(3), "acacia::tonemap");
        assert_eq!(feature_id(4), "acacia::anti_aliasing");
        assert_eq!(feature_id(5), "acacia::composite");

        clear_world_ptr();
    }

    #[test]
    fn apply_config_accepts_native_decal_feature() {
        let mut world = setup_empty();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::gbuffer"
enabled = true

[[features]]
id = "acacia::depth_copy"
enabled = true

[[features]]
id = "acacia::decals"
enabled = true

[[features]]
id = "acacia::deferred_lighting"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 6);
        assert_eq!(feature_id(0), "acacia::gbuffer");
        assert_eq!(feature_id(1), "acacia::depth_copy");
        assert_eq!(feature_id(2), "acacia::decals");
        assert_eq!(feature_id(3), "acacia::deferred_lighting");

        clear_world_ptr();
    }

    #[test]
    fn apply_config_accepts_native_indirect_draw_feature() {
        let mut world = setup_empty();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::indirect_draw"
enabled = true
settings = { max_draws = 512, compact_draws = true }

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 4);
        assert_eq!(feature_id(0), "acacia::indirect_draw");
        assert_eq!(feature_id(1), "acacia::opaque_unlit");

        clear_world_ptr();
    }

    #[test]
    fn apply_config_accepts_forward_plus_feature_order() {
        let mut world = setup_empty();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::forward_plus_lighting"
enabled = true
settings = { tile_size = 16, cluster_count_z = 12, max_lights_per_cluster = 32 }

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 3);
        assert_eq!(feature_id(0), "acacia::forward_plus_lighting");

        clear_world_ptr();
    }

    #[test]
    fn apply_config_rejects_forward_plus_after_opaque() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::forward_plus_lighting"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(feature_id(0), "acacia::opaque");

        clear_world_ptr();
    }

    #[test]
    fn apply_config_rejects_target_only_post_modes() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::color_grading"
enabled = true
settings = { mode = 2 }

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(feature_id(0), "acacia::opaque");

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::anti_aliasing"
enabled = true
settings = { mode = 2 }
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(feature_id(0), "acacia::opaque");

        clear_world_ptr();
    }

    #[test]
    fn apply_config_applies_render_target_settings() {
        let mut world = setup_empty();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[render_target]
render_scale = 0.75
hdr_format = "rg11b10_ufloat"
ldr_format = "bgra8_unorm"
depth_format = "depth24_plus"
sample_count = 1

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        let target_settings = world.resource::<RenderTargetSettings>();
        assert_eq!(target_settings.render_scale, 0.75);
        assert_eq!(
            target_settings.hdr_format,
            acacia_gpu::TextureFormat::Rg11b10Ufloat
        );
        assert_eq!(
            target_settings.ldr_format,
            acacia_gpu::TextureFormat::Bgra8Unorm
        );
        assert_eq!(
            target_settings.depth_format,
            acacia_gpu::TextureFormat::Depth24Plus
        );
        assert_eq!(target_settings.sample_count, 1);

        clear_world_ptr();
    }

    #[test]
    fn apply_config_invalid_render_target_setting_returns_invalid_argument() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[render_target]
render_scale = 0.0

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
        assert_eq!(feature_id(0), "acacia::opaque");

        clear_world_ptr();
    }

    #[test]
    fn apply_config_accepts_supported_msaa_sample_count() {
        let mut world = setup_empty();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[render_target]
sample_count = 4

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        let target_settings = world.resource::<RenderTargetSettings>();
        assert_eq!(target_settings.sample_count, 4);

        clear_world_ptr();
    }

    #[test]
    fn apply_config_rejects_invalid_msaa_sample_count() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[render_target]
sample_count = 3

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
        assert_eq!(feature_id(0), "acacia::opaque");

        clear_world_ptr();
    }

    #[test]
    fn apply_config_applies_shadow_and_tonemap_settings() {
        let mut world = setup_empty();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::shadow_csm"
enabled = true
settings = { atlas_size = 4096, cascade_count = 3, max_distance = 250.0, depth_bias = 0.01, slope_bias = 0.02, normal_bias = 0.03, filter_radius = 2, cascade_split_lambda = 0.75, quality = 2 }

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
settings = { exposure = 1.5, contrast = 1.2 }
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 3);
        assert_eq!(feature_id(0), "acacia::shadow_csm");
        assert_eq!(feature_id(1), "acacia::opaque_unlit");
        assert_eq!(feature_id(2), "acacia::tonemap");

        let shadow_config = world.resource::<ShadowConfig>();
        assert_eq!(shadow_config.atlas_size, 4096);
        assert_eq!(shadow_config.cascade_count, 3);
        assert_eq!(shadow_config.max_distance, 250.0);
        assert_eq!(shadow_config.depth_bias, 0.01);
        assert_eq!(shadow_config.slope_bias, 0.02);
        assert_eq!(shadow_config.normal_bias, 0.03);
        assert_eq!(shadow_config.filter_radius, 2);
        assert_eq!(shadow_config.cascade_split_lambda, 0.75);
        assert_eq!(shadow_config.quality, ShadowQuality::High);

        clear_world_ptr();
    }

    #[test]
    fn apply_config_invalid_shadow_setting_returns_invalid_argument() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::shadow_csm"
enabled = true
settings = { cascade_count = 9 }
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
        assert_eq!(feature_id(0), "acacia::opaque");

        clear_world_ptr();
    }

    #[test]
    fn apply_config_disabled_shadow_removes_shadow_config() {
        let mut world = setup_empty();
        world.insert_resource(ShadowConfig::default());
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::shadow_csm"
enabled = false
settings = { atlas_size = 4096, cascade_count = 3 }
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 1);
        assert_eq!(feature_id(0), "acacia::shadow_csm");
        assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 0);
        assert!(world.get_resource::<ShadowConfig>().is_none());

        clear_world_ptr();
    }

    #[test]
    fn apply_config_invalid_feature_setting_returns_invalid_argument() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::ssao"
enabled = true
settings = { radius = "wide" }
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
        assert_eq!(feature_id(0), "acacia::opaque");

        clear_world_ptr();
    }

    #[test]
    fn apply_config_unknown_feature_returns_invalid_argument_without_replacing_pipeline() {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::not_registered"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
        assert_eq!(feature_id(0), "acacia::opaque");

        clear_world_ptr();
    }

    #[test]
    fn apply_config_invalid_feature_dependencies_return_invalid_argument_without_replacing_pipeline(
    ) {
        let mut world = setup_populated();
        set_world_ptr(&mut world as *mut World);

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
        assert_eq!(feature_id(0), "acacia::opaque");

        clear_world_ptr();
    }

    #[test]
    fn apply_config_invalid_toml_returns_invalid_argument() {
        let mut world = setup_empty();
        set_world_ptr(&mut world as *mut World);

        let config = b"[[features]\nid = ";
        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn apply_config_no_world_returns_internal_error() {
        clear_world_ptr();

        let config = br#"type = "AcaciaRendererAsset"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::InternalError);
    }
}

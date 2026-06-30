use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, SamplerCache, TextureFormat, TextureStore,
};
use acacia_material::{
    CompositeFeature, DecalFeature, DefaultMaterialBindGroups, DeferredLightingFeature,
    ForwardPlusConfig, ForwardPlusLightingFeature, GBufferFeature, MaterialBindGroupStore,
    OpaqueUnlitFeature, ShadowDepthPipelineRes, ShadowFeature, SkyboxCubemapConfig, SkyboxFeature,
    TonemapConfig, TonemapFeature, TransparentFeature,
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
#[cfg(feature = "acacia-ui")]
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
        #[cfg(feature = "acacia-ui")]
        "acacia::ui_overlay" => Ok(Box::new(UiOverlayFeature)),
        #[cfg(feature = "acacia-ui")]
        "acacia::ui_screen_camera" => Ok(Box::new(UiScreenCameraFeature)),
        #[cfg(feature = "acacia-ui")]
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

fn setting_string(settings: &toml::Table, key: &str) -> Result<Option<String>, String> {
    let Some(value) = settings.get(key) else {
        return Ok(None);
    };

    let Some(value) = value.as_str() else {
        return Err(format!("setting \"{key}\" must be a string"));
    };
    if value.is_empty() {
        return Ok(None);
    }
    Ok(Some(value.to_string()))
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
    skybox_config: Option<SkyboxCubemapConfig>,
    target_settings: RenderTargetSettings,
}

/// Face keys for the skybox cubemap settings, in `Skybox` layer order.
const SKYBOX_FACE_KEYS: [&str; 6] = [
    "face_px", "face_nx", "face_py", "face_ny", "face_pz", "face_nz",
];

/// Parse the optional cubemap settings of the `acacia::skybox` feature.
/// Returns `Ok(None)` when no faces are set (the skybox stays disabled
/// until something else populates the `Skybox` resource); setting only
/// some of the six faces is an error.
fn skybox_config_from_settings(
    settings: &toml::Table,
) -> Result<Option<SkyboxCubemapConfig>, String> {
    let mut faces = Vec::with_capacity(6);
    for key in SKYBOX_FACE_KEYS {
        faces.push(setting_string(settings, key)?);
    }
    if faces.iter().all(Option::is_none) {
        return Ok(None);
    }
    if let Some(index) = faces.iter().position(Option::is_none) {
        return Err(format!(
            "skybox cubemap needs all six faces; setting \"{}\" is missing",
            SKYBOX_FACE_KEYS[index]
        ));
    }

    let faces: Vec<String> = faces.into_iter().map(Option::unwrap).collect();
    Ok(Some(SkyboxCubemapConfig {
        faces: faces.try_into().expect("six face keys"),
        intensity: setting_non_negative_f32(settings, "intensity", 1.0)?,
    }))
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
    let mut skybox_config = None;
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
        if feature_config.id == "acacia::skybox" && feature_config.enabled {
            skybox_config = skybox_config_from_settings(&feature_config.settings)?;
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
        skybox_config,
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
        // The cubemap itself is built by the load_skybox_cubemap PreRender
        // system, which also tears the skybox down when the config goes away.
        if let Some(skybox_config) = built.skybox_config {
            world.insert_resource(skybox_config);
        } else {
            world.remove_resource::<SkyboxCubemapConfig>();
        }
        rebuild_material_pipeline_resources(world, &built.target_settings);
        world.insert_resource(built.target_settings);
        // The config vocabulary only covers the built-in features; anything
        // a plugin registered directly (terrain, tilemap, ...) would be
        // silently dropped by the wholesale replace, so carry those entries
        // over in their original relative order.
        let mut pipeline = built.pipeline;
        if let Some(previous) = world.remove_resource::<RenderPipeline>() {
            for (feature, enabled) in previous.into_features() {
                if !is_initial_native_feature(feature.id()) {
                    pipeline.add_feature_enabled(feature, enabled);
                }
            }
        }
        world.insert_resource(pipeline);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Authored rendering paths that the additive merge understands. Mirrors the
/// managed `AcaciaRenderingPath` enum (0=Forward, 1=ForwardPlus, 2=Deferred).
const RENDERING_PATH_FORWARD: i64 = 0;
const RENDERING_PATH_FORWARD_PLUS: i64 = 1;
const RENDERING_PATH_DEFERRED: i64 = 2;

/// Canonical pipeline ordering rank for a builtin feature id. Lower ranks sort
/// earlier. Derived from the same ordering knowledge `validate_initial_arp_order`
/// encodes (shadow/lighting before opaque; opaque before skybox/transparent;
/// bloom and the other post-process passes before tonemap; tonemap before the
/// UI passes; UI before composite). Plugin-defined ids that are not authorable
/// (`acacia::*_gpu_cull`, `acacia::terrain_*`) are intentionally absent: the
/// merge never inserts them, it only preserves the ones the plugins placed.
///
/// Returns `None` for ids with no canonical home, which makes an *insert* of
/// such an id a loud error rather than a silent append.
fn canonical_feature_rank(id: &str) -> Option<u32> {
    let rank = match id {
        "acacia::shadow_csm" => 10,
        "acacia::forward_plus_lighting" => 20,
        "acacia::gbuffer" => 30,
        "acacia::deferred_lighting" => 40,
        "acacia::decals" => 50,
        "acacia::ssao" => 60,
        "acacia::opaque_unlit" => 70,
        "acacia::skybox" => 80,
        "acacia::transparent" => 90,
        "acacia::depth_copy" => 100,
        "acacia::ssr" => 110,
        "acacia::volumetric" => 120,
        "acacia::bloom" => 130,
        "acacia::color_grading" => 140,
        "acacia::tonemap" => 150,
        "acacia::anti_aliasing" => 160,
        "acacia::ui_world_space" => 170,
        "acacia::ui_screen_camera" => 180,
        "acacia::ui_overlay" => 190,
        "acacia::composite" => 200,
        _ => return None,
    };
    Some(rank)
}

/// Compute the insertion index for an absent authored feature so that it lands
/// at its canonical position relative to the features already in the pipeline.
///
/// `existing_ids` is the live pipeline's feature ids in order. The new feature is
/// placed before the first existing feature whose canonical rank is strictly
/// greater than the new feature's rank. Features the canonical table does not
/// know (e.g. plugin-only `acacia::lit_gpu_cull`) act as "rank +inf" anchors:
/// they never pull the insertion point earlier, so plugin features keep their
/// relative order. When every existing feature ranks lower (or is unknown and
/// thus skipped), the feature appends at the end.
fn canonical_insert_index(existing_ids: &[&str], new_rank: u32) -> usize {
    for (index, id) in existing_ids.iter().enumerate() {
        if let Some(rank) = canonical_feature_rank(id) {
            if rank > new_rank {
                return index;
            }
        }
    }
    existing_ids.len()
}

/// Validate the authored `rendering_path` against the plugin-assembled baseline.
///
/// The runtime pipeline is always the deferred(+unlit) shape the plugins build;
/// `rendering_path` selection is not yet wired to actually reshape it. So any
/// authored path other than Deferred is a loud, visible mismatch rather than a
/// silent ignore.
fn validate_rendering_path(
    rendering_path: Option<i64>,
    pipeline: &RenderPipeline,
) -> Result<(), String> {
    let Some(path) = rendering_path else {
        return Ok(());
    };

    let info = pipeline.feature_info();
    let baseline_is_deferred = info.iter().any(|f| f.id == "acacia::gbuffer")
        && info.iter().any(|f| f.id == "acacia::deferred_lighting");
    let baseline_label = if baseline_is_deferred {
        "deferred"
    } else {
        "forward"
    };

    let path_matches = match path {
        RENDERING_PATH_DEFERRED => baseline_is_deferred,
        RENDERING_PATH_FORWARD | RENDERING_PATH_FORWARD_PLUS => !baseline_is_deferred,
        _ => false,
    };

    if path_matches {
        Ok(())
    } else {
        let path_label = match path {
            RENDERING_PATH_FORWARD => "Forward".to_string(),
            RENDERING_PATH_FORWARD_PLUS => "ForwardPlus".to_string(),
            RENDERING_PATH_DEFERRED => "Deferred".to_string(),
            other => format!("rendering_path={other}"),
        };
        Err(format!(
            "authored renderer rendering_path '{path_label}' does not match the plugin-assembled \
             baseline ('{baseline_label}'); rendering-path selection is not yet wired, so the \
             baseline shape cannot be reselected. Set the renderer asset's rendering_path to match \
             the baseline."
        ))
    }
}

/// One resolved merge step, fully validated before any mutation occurs.
enum MergeOp {
    /// Replace the feature already present at `id` (authored config wins).
    Replace {
        id: String,
        feature: Box<dyn RenderFeature>,
        enabled: bool,
    },
    /// Insert an absent feature; its index is recomputed at apply time against
    /// the by-then-current pipeline so earlier inserts shift it correctly.
    Insert {
        id: String,
        feature: Box<dyn RenderFeature>,
        enabled: bool,
        rank: u32,
    },
}

/// Resolve the authored config into an ordered list of merge operations without
/// touching the pipeline. Every fallible step (rendering-path validation,
/// builtin-factory construction, canonical-position lookup) runs here, so a
/// returned `Ok` guarantees the subsequent apply cannot fail partway and corrupt
/// the live pipeline. Author-first additive semantics:
///   * Plugin-registered features are preserved untouched -- never removed,
///     never reordered relative to each other.
///   * An authored feature already present: rebuilt from the authored settings
///     via the builtin factory and replaced in place (same index).
///   * An authored feature absent but known to the factory and with a canonical
///     position: constructed and inserted there.
///   * An authored feature id the factory does not know, or with no canonical
///     home: loud error.
///   * `rendering_path` mismatch with the baseline: loud error.
fn plan_authored_merge(
    config: &PipelineConfig,
    pipeline: &RenderPipeline,
) -> Result<Vec<MergeOp>, String> {
    validate_rendering_path(config.rendering_path, pipeline)?;

    let present_ids: Vec<String> = pipeline
        .feature_info()
        .iter()
        .map(|f| f.id.to_string())
        .collect();

    let mut ops = Vec::with_capacity(config.features.len());
    for feature_config in &config.features {
        let id = feature_config.id.as_str();
        let feature = builtin_feature(id, &feature_config.settings).map_err(|err| {
            format!("authored renderer references {err}; it cannot be merged into the pipeline")
        })?;

        if present_ids.iter().any(|existing| existing == id) {
            ops.push(MergeOp::Replace {
                id: id.to_string(),
                feature,
                enabled: feature_config.enabled,
            });
        } else {
            let Some(rank) = canonical_feature_rank(id) else {
                return Err(format!(
                    "authored render feature \"{id}\" has no canonical pipeline position and \
                     cannot be inserted by the startup merge"
                ));
            };
            ops.push(MergeOp::Insert {
                id: id.to_string(),
                feature,
                enabled: feature_config.enabled,
                rank,
            });
        }
    }

    Ok(ops)
}

/// Apply pre-validated merge operations to the live pipeline. Infallible by
/// construction: every operation was resolved by [`plan_authored_merge`].
fn apply_authored_merge(ops: Vec<MergeOp>, pipeline: &mut RenderPipeline) {
    for op in ops {
        match op {
            MergeOp::Replace {
                id,
                feature,
                enabled,
            } => {
                let index = pipeline
                    .feature_info()
                    .iter()
                    .position(|f| f.id == id)
                    .expect("planned Replace target must still be present");
                pipeline.remove_feature(&id);
                pipeline.insert_feature(index, feature);
                pipeline.set_feature_enabled(&id, enabled);
            }
            MergeOp::Insert {
                id,
                feature,
                enabled,
                rank,
            } => {
                let existing_ids: Vec<&str> =
                    pipeline.feature_info().iter().map(|f| f.id).collect();
                let index = canonical_insert_index(&existing_ids, rank);
                pipeline.insert_feature(index, feature);
                pipeline.set_feature_enabled(&id, enabled);
            }
        }
    }
}

/// Plan, apply, and re-validate the additive merge. Returns an error (leaving
/// the pipeline untouched) if planning or post-merge validation fails.
fn merge_authored_config_into_pipeline(
    config: &PipelineConfig,
    pipeline: &mut RenderPipeline,
) -> Result<(), String> {
    let ops = plan_authored_merge(config, pipeline)?;
    apply_authored_merge(ops, pipeline);

    if let Err(errors) = pipeline.validate() {
        let message = errors
            .into_iter()
            .map(|error| error.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(format!(
            "render pipeline validation failed after additive merge: {message}"
        ));
    }

    Ok(())
}

/// Merge an authored renderer config additively into the live render pipeline.
///
/// Unlike [`acacia_render_pipeline_apply_config`], which replaces the pipeline
/// wholesale from scratch, this preserves the plugin-assembled baseline and
/// layers the authored renderer asset's features on top: authored configuration
/// wins for features already present, absent-but-known features are inserted at
/// their canonical position, and unknown ids or a `rendering_path` that does not
/// match the baseline are loud errors. Used by the startup merge so an authored
/// post-process feature (e.g. bloom) reaches the live pipeline without dropping
/// the plugin-defined GPU-cull/terrain passes the full replace cannot rebuild.
///
/// # Safety
///
/// `config_ptr` must point to `config_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_pipeline_apply_config_additive(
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

    match with_world_mut(|world| {
        let Some(pipeline) = world.get_resource_mut::<RenderPipeline>() else {
            set_last_error("no RenderPipeline resource present to merge into");
            return StatusCode::InternalError;
        };
        // The merge plans (and validates) every step before mutating, so a
        // planning error leaves the plugin-assembled baseline untouched.
        match merge_authored_config_into_pipeline(&config, pipeline) {
            Ok(()) => StatusCode::Ok,
            Err(err) => {
                set_last_error(&err);
                StatusCode::InvalidArgument
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests;

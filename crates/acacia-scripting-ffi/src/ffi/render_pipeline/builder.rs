use acacia_gpu::TextureFormat;
use acacia_material::SkyboxCubemapConfig;
use acacia_render::shadow::{ShadowConfig, ShadowQuality};
use acacia_render::{
    IndirectDrawConfig, PipelineConfig, RenderPipeline, RenderTargetConfig, RenderTargetSettings,
};

use super::builtin::{builtin_feature_with_context, BuiltinFeatureContext};
use super::settings::{
    indirect_draw_config_from_settings, setting_f32_in_range, setting_non_negative_f32,
    setting_positive_f32, setting_string, setting_u32, setting_u32_at_least, setting_u32_in_range,
};

pub(super) fn is_native_feature(id: &str) -> bool {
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
            | "acacia::render2d"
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
        "acacia::hiz_build" | "acacia::ssr" | "acacia::gpu_cull" | "acacia::skinned_meshes"
    )
}

pub(super) struct BuiltPipeline {
    pub(super) pipeline: RenderPipeline,
    pub(super) shadow_config: Option<ShadowConfig>,
    pub(super) indirect_draw_config: Option<IndirectDrawConfig>,
    pub(super) skybox_config: Option<SkyboxCubemapConfig>,
    pub(super) target_settings: RenderTargetSettings,
}

const SKYBOX_FACE_KEYS: [&str; 6] = [
    "face_px", "face_nx", "face_py", "face_ny", "face_pz", "face_nz",
];
const RENDERER_3D_ASSET_TYPE: &str = "AcaciaRenderer3DAsset";
const RENDERER_2D_ASSET_TYPE: &str = "AcaciaRenderer2DAsset";
const ABSTRACT_RENDERER_ASSET_TYPE: &str = "AcaciaRendererAsset";

fn short_asset_type(asset_type: &str) -> &str {
    asset_type
        .strip_prefix("Acacia.Engine.")
        .unwrap_or(asset_type)
}

pub(super) fn validate_renderer_asset_type(config: &PipelineConfig) -> Result<(), String> {
    let Some(asset_type) = config.asset_type.as_deref() else {
        return Ok(());
    };
    match short_asset_type(asset_type) {
        RENDERER_3D_ASSET_TYPE | RENDERER_2D_ASSET_TYPE => Ok(()),
        ABSTRACT_RENDERER_ASSET_TYPE => Err(
            "AcaciaRendererAsset is abstract; use AcaciaRenderer3DAsset or AcaciaRenderer2DAsset"
                .to_string(),
        ),
        other => Err(format!(
            "unsupported renderer asset type \"{other}\"; expected AcaciaRenderer3DAsset or AcaciaRenderer2DAsset"
        )),
    }
}

pub(super) fn is_2d_renderer_config(config: &PipelineConfig) -> bool {
    config.asset_type.as_deref().map(short_asset_type) == Some(RENDERER_2D_ASSET_TYPE)
}

fn skybox_config_from_settings(
    settings: &acacia_binary::Table,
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

fn shadow_config_from_settings(settings: &acacia_binary::Table) -> Result<ShadowConfig, String> {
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

fn shadow_quality_from_settings(settings: &acacia_binary::Table) -> Result<ShadowQuality, String> {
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

pub(super) fn build_pipeline_from_config(config: &PipelineConfig) -> Result<BuiltPipeline, String> {
    let mut pipeline = RenderPipeline::new();
    let mut shadow_config = None;
    let mut indirect_draw_config = None;
    let mut skybox_config = None;
    let target_settings = render_target_settings_from_config(&config.render_target)?;
    validate_renderer_asset_type(config)?;
    validate_authored_pipeline_order(config)?;
    let builtin_context = if is_2d_renderer_config(config) {
        BuiltinFeatureContext::Renderer2D
    } else {
        BuiltinFeatureContext::Standard
    };
    for feature_config in &config.features {
        if !is_native_feature(&feature_config.id) {
            if is_unsupported_feature(&feature_config.id) {
                if feature_config.enabled {
                    return Err(format!(
                        "render feature \"{}\" is not supported by the authored render pipeline",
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

        let feature = builtin_feature_with_context(
            &feature_config.id,
            &feature_config.settings,
            builtin_context,
        )?;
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

fn validate_authored_pipeline_order(config: &PipelineConfig) -> Result<(), String> {
    let is_2d_renderer = is_2d_renderer_config(config);

    require_feature_before(config, "acacia::gbuffer", "acacia::depth_copy")?;
    require_feature_before(config, "acacia::depth_copy", "acacia::decals")?;
    require_feature_before(config, "acacia::depth_copy", "acacia::ssao")?;
    require_feature_before(config, "acacia::decals", "acacia::ssao")?;
    require_feature_before(config, "acacia::decals", "acacia::deferred_lighting")?;
    require_feature_before(config, "acacia::ssao", "acacia::deferred_lighting")?;
    require_feature_before(config, "acacia::deferred_lighting", "acacia::ssr")?;
    require_feature_before(config, "acacia::ssr", "acacia::tonemap")?;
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
    if !is_2d_renderer {
        require_feature_before(config, "acacia::tonemap", "acacia::render2d")?;
    }
    require_feature_before(config, "acacia::render2d", "acacia::ui_world_space")?;
    require_feature_before(config, "acacia::render2d", "acacia::ui_screen_camera")?;
    require_feature_before(config, "acacia::render2d", "acacia::ui_overlay")?;
    require_feature_before(config, "acacia::render2d", "acacia::composite")?;
    require_feature_before(config, "acacia::tonemap", "acacia::ui_screen_camera")?;
    if !is_2d_renderer {
        require_feature_before(config, "acacia::tonemap", "acacia::ui_overlay")?;
    }
    require_feature_before(config, "acacia::ui_screen_camera", "acacia::composite")?;
    if is_2d_renderer {
        require_feature_before(config, "acacia::composite", "acacia::ui_overlay")?;
    } else {
        require_feature_before(config, "acacia::ui_overlay", "acacia::composite")?;
    }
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
        "rgba16_float" => Ok(TextureFormat::Rgba16Float),
        "rgba32_float" => Ok(TextureFormat::Rgba32Float),
        "rg11b10_ufloat" => Ok(TextureFormat::Rg11b10Ufloat),
        _ => Err(format!("unsupported render_target.hdr_format: \"{value}\"")),
    }
}

fn parse_ldr_format(value: &str) -> Result<TextureFormat, String> {
    match value {
        "rgba8_unorm_srgb" => Ok(TextureFormat::Rgba8UnormSrgb),
        "bgra8_unorm_srgb" => Ok(TextureFormat::Bgra8UnormSrgb),
        "rgba8_unorm" => Ok(TextureFormat::Rgba8Unorm),
        "bgra8_unorm" => Ok(TextureFormat::Bgra8Unorm),
        _ => Err(format!("unsupported render_target.ldr_format: \"{value}\"")),
    }
}

fn parse_depth_format(value: &str) -> Result<TextureFormat, String> {
    match value {
        "depth32_float" => Ok(TextureFormat::Depth32Float),
        "depth24_plus" => Ok(TextureFormat::Depth24Plus),
        "depth24_plus_stencil8" => Ok(TextureFormat::Depth24PlusStencil8),
        _ => Err(format!(
            "unsupported render_target.depth_format: \"{value}\""
        )),
    }
}

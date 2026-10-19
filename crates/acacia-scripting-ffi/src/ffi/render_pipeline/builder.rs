#[cfg(feature = "acacia-rendering3d")]
use acacia_light3d::shadow::{ShadowConfig, ShadowQuality};
#[cfg(feature = "acacia-rendering3d")]
use acacia_material::SkyboxCubemapConfig;
use acacia_render::config::{
    authored_rendering_path, is_2d_renderer_config, shape_for_rendering_path,
    validate_authored_pipeline_order, validate_renderer_asset_type, RendererContext,
};
use acacia_render::{PipelineConfig, RenderFeature, RenderPipeline};
#[cfg(feature = "acacia-rendering3d")]
use acacia_render3d::{indirect_draw_config_from_settings, IndirectDrawConfig};

// The full-replace builder configures shadows, indirect draw, and the skybox
// cubemap through these helpers; every one of those subjects is a 3D-only
// concrete feature, so the helpers are unused in a render2d-only build. They
// live with the render packages now, so this crate reads authored settings the
// same way every player does.
#[cfg(feature = "acacia-rendering3d")]
use acacia_render::config::settings::{
    setting_f32_in_range, setting_non_negative_f32, setting_positive_f32, setting_string,
    setting_u32, setting_u32_at_least, setting_u32_in_range,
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
    /// One message for each feature the config turns on that its rendering
    /// path draws without.
    pub(super) dropped: Vec<String>,
    #[cfg(feature = "acacia-rendering3d")]
    pub(super) shadow_config: Option<ShadowConfig>,
    #[cfg(feature = "acacia-rendering3d")]
    pub(super) indirect_draw_config: Option<IndirectDrawConfig>,
    #[cfg(feature = "acacia-rendering3d")]
    pub(super) skybox_config: Option<SkyboxCubemapConfig>,
}

#[cfg(feature = "acacia-rendering3d")]
const SKYBOX_FACE_KEYS: [&str; 6] = [
    "face_px", "face_nx", "face_py", "face_ny", "face_pz", "face_nz",
];

#[cfg(feature = "acacia-rendering3d")]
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

#[cfg(feature = "acacia-rendering3d")]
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
            acacia_light3d::shadow::MAX_CASCADES as u32,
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

#[cfg(feature = "acacia-rendering3d")]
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

#[cfg(feature = "acacia-rendering3d")]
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

/// Build the wholesale-replacement pipeline from a compiled `PipelineConfig`.
///
/// `build_feature` constructs the concrete `RenderFeature` for an authored id;
/// the caller injects a registry-backed closure so a script can only construct
/// features whose package plugin is actually in the composition -- the concrete
/// feature types live downstream of this crate.
///
/// The pipeline is shaped for the rendering path the config names the way the
/// additive merge shapes it, so a feature the path draws without stays in the
/// pipeline turned off, and each one the config turns on is reported once.
pub(super) fn build_pipeline_from_config(
    config: &PipelineConfig,
    mut build_feature: impl FnMut(
        &str,
        &acacia_binary::Table,
        RendererContext,
    ) -> Result<Box<dyn RenderFeature>, String>,
) -> Result<BuiltPipeline, String> {
    let mut pipeline = RenderPipeline::new();
    #[cfg(feature = "acacia-rendering3d")]
    let mut shadow_config = None;
    #[cfg(feature = "acacia-rendering3d")]
    let mut indirect_draw_config = None;
    #[cfg(feature = "acacia-rendering3d")]
    let mut skybox_config = None;
    validate_renderer_asset_type(config)?;
    validate_authored_pipeline_order(config)?;
    let path = authored_rendering_path(config)?;
    let builtin_context = if is_2d_renderer_config(config) {
        RendererContext::Renderer2D
    } else {
        RendererContext::Renderer3D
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

        #[cfg(feature = "acacia-rendering3d")]
        if feature_config.id == "acacia::shadow_csm" {
            let config = shadow_config_from_settings(&feature_config.settings)?;
            if feature_config.enabled {
                shadow_config = Some(config);
            }
        }
        #[cfg(feature = "acacia-rendering3d")]
        if feature_config.id == "acacia::indirect_draw" && feature_config.enabled {
            indirect_draw_config = Some(indirect_draw_config_from_settings(
                &feature_config.settings,
            )?);
        }
        #[cfg(feature = "acacia-rendering3d")]
        if feature_config.id == "acacia::skybox" && feature_config.enabled {
            skybox_config = skybox_config_from_settings(&feature_config.settings)?;
        }

        let feature = build_feature(
            &feature_config.id,
            &feature_config.settings,
            builtin_context,
        )?;
        pipeline.add_feature_enabled(feature, feature_config.enabled);
    }
    let dropped = shape_for_rendering_path(config, path, &mut pipeline);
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
        dropped,
        #[cfg(feature = "acacia-rendering3d")]
        shadow_config,
        #[cfg(feature = "acacia-rendering3d")]
        indirect_draw_config,
        #[cfg(feature = "acacia-rendering3d")]
        skybox_config,
    })
}

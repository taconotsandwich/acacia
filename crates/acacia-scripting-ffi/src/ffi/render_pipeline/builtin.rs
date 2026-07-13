use acacia_material::{
    CompositeFeature, DecalFeature, DeferredLightingFeature, ForwardPlusConfig,
    ForwardPlusLightingFeature, GBufferFeature, OpaqueUnlitFeature, ShadowFeature, SkyboxFeature,
    TonemapConfig, TonemapFeature, TransparentFeature,
};
use acacia_post::{
    AntiAliasingConfig, AntiAliasingFeature, BloomConfig, BloomFeature, ColorGradingConfig,
    ColorGradingFeature, DepthCopyFeature, HiZBuildFeature, HiZConfig, SsaoConfig, SsaoFeature,
    SsrConfig, SsrFeature, VolumetricConfig, VolumetricFeature,
};
use acacia_render::RenderFeature;
#[cfg(feature = "acacia-ui")]
use acacia_ui_paint::{
    UiOverlayFeature, UiOverlayTargetFeature, UiScreenCameraFeature, UiWorldSpaceFeature,
};

use super::settings::{
    anti_aliasing_mode_from_settings, color_grading_mode_from_settings,
    indirect_draw_config_from_settings, setting_bool, setting_f32, setting_f32_in_range,
    setting_non_negative_f32, setting_u32, setting_u32_at_least,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BuiltinFeatureContext {
    Standard,
    Renderer2D,
}

#[cfg(test)]
pub(super) fn builtin_feature(
    id: &str,
    settings: &toml::Table,
) -> Result<Box<dyn RenderFeature>, String> {
    builtin_feature_with_context(id, settings, BuiltinFeatureContext::Standard)
}

pub(super) fn builtin_feature_with_context(
    id: &str,
    settings: &toml::Table,
    _context: BuiltinFeatureContext,
) -> Result<Box<dyn RenderFeature>, String> {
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
        #[cfg(feature = "acacia-render2d")]
        "acacia::render2d" => Ok(Box::new(acacia_tilemap::Render2DFeature::with_target(
            "ldr",
        ))),
        #[cfg(feature = "acacia-ui")]
        "acacia::ui_overlay" => match _context {
            BuiltinFeatureContext::Standard => Ok(Box::new(UiOverlayFeature)),
            BuiltinFeatureContext::Renderer2D => Ok(Box::new(UiOverlayTargetFeature::new(
                acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
            ))),
        },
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

//! Constructors for the authored render features `acacia-material` (together with
//! `acacia-post` and `acacia-render`'s `render3d` gate) implements.
//!
//! [`register_authored_feature_constructors`] fills the world's
//! [`RenderFeatureConstructorRegistry`] with a constructor for every catalog
//! feature whose `required_package` is `acacia-render3d`. It is called from
//! `UnlitPlugin` build -- the base plugin every render3d composition adds -- so an
//! authored pipeline can construct exactly the 3D features this package
//! composition compiles in.

use acacia_binary::Table;
use acacia_post::{
    AntiAliasingConfig, AntiAliasingFeature, AntiAliasingMode, BloomConfig, BloomFeature,
    ColorGradingConfig, ColorGradingFeature, ColorGradingMode, DepthCopyFeature, SsaoConfig,
    SsaoFeature,
};
use acacia_render::config::settings::{
    indirect_draw_config_from_settings, setting_f32, setting_f32_in_range,
    setting_non_negative_f32, setting_u32, setting_u32_at_least,
};
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::IndirectDrawFeature;

use crate::{
    CompositeFeature, DecalFeature, DeferredLightingFeature, ForwardPlusConfig,
    ForwardPlusLightingFeature, GBufferFeature, OpaqueUnlitFeature, ShadowFeature, SkyboxFeature,
    TonemapConfig, TonemapFeature, TransparentFeature,
};

/// Register every `acacia-render3d` catalog feature's constructor into `registry`.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    registry.register("acacia::shadow_csm", |_settings, _context| {
        Ok(Box::new(ShadowFeature))
    });
    registry.register("acacia::forward_plus_lighting", |settings, _context| {
        Ok(Box::new(ForwardPlusLightingFeature::with_config(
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
        )))
    });
    registry.register("acacia::opaque_unlit", |_settings, _context| {
        Ok(Box::new(OpaqueUnlitFeature))
    });
    registry.register("acacia::transparent", |_settings, _context| {
        Ok(Box::new(TransparentFeature))
    });
    registry.register("acacia::gbuffer", |_settings, _context| {
        Ok(Box::new(GBufferFeature))
    });
    registry.register("acacia::depth_copy", |_settings, _context| {
        Ok(Box::new(DepthCopyFeature))
    });
    registry.register("acacia::decals", |_settings, _context| {
        Ok(Box::new(DecalFeature))
    });
    registry.register("acacia::ssao", |settings, _context| {
        Ok(Box::new(SsaoFeature::with_config(SsaoConfig {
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
        })))
    });
    registry.register("acacia::deferred_lighting", |_settings, _context| {
        Ok(Box::new(DeferredLightingFeature))
    });
    registry.register("acacia::skybox", |_settings, _context| {
        Ok(Box::new(SkyboxFeature))
    });
    registry.register("acacia::bloom", |settings, _context| {
        Ok(Box::new(BloomFeature::with_config(BloomConfig {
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
        })))
    });
    registry.register("acacia::color_grading", |settings, _context| {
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
    });
    registry.register("acacia::tonemap", |settings, _context| {
        Ok(Box::new(TonemapFeature::with_config(TonemapConfig {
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
        })))
    });
    registry.register("acacia::anti_aliasing", |settings, _context| {
        let defaults = AntiAliasingConfig::default();
        Ok(Box::new(AntiAliasingFeature::with_config(
            AntiAliasingConfig {
                mode: anti_aliasing_mode_from_settings(settings)?,
                quality: setting_u32(settings, "quality", defaults.quality)?,
                sharpness: setting_non_negative_f32(settings, "sharpness", defaults.sharpness)?,
            },
        )))
    });
    registry.register("acacia::composite", |_settings, _context| {
        Ok(Box::new(CompositeFeature))
    });
    registry.register("acacia::indirect_draw", |settings, _context| {
        Ok(Box::new(IndirectDrawFeature::with_config(
            indirect_draw_config_from_settings(settings)?,
        )))
    });
}

/// Parse the `mode` setting into a [`ColorGradingMode`], rejecting unsupported
/// LUT grading. Ported verbatim from the scripting-FFI feature factory so the
/// registry path interprets authored color-grading modes identically.
fn color_grading_mode_from_settings(settings: &Table) -> Result<ColorGradingMode, String> {
    match setting_u32(settings, "mode", 1)? {
        0 => Ok(ColorGradingMode::Off),
        1 => Ok(ColorGradingMode::Simple),
        2 => Err("setting \"mode\" uses unsupported LUT color grading".to_string()),
        value => Err(format!(
            "setting \"mode\" must be 0 (Off) or 1 (Simple); got unsupported value {value}"
        )),
    }
}

/// Parse the `mode` setting into an [`AntiAliasingMode`], rejecting unsupported
/// SMAA/TAA. Ported verbatim from the scripting-FFI feature factory.
fn anti_aliasing_mode_from_settings(settings: &Table) -> Result<AntiAliasingMode, String> {
    match setting_u32(settings, "mode", 1)? {
        0 => Ok(AntiAliasingMode::None),
        1 => Ok(AntiAliasingMode::Fxaa),
        2 => Err("setting \"mode\" uses unsupported SMAA".to_string()),
        3 => Err("setting \"mode\" uses unsupported TAA".to_string()),
        value => Err(format!(
            "setting \"mode\" must be 0 (None) or 1 (Fxaa); got unsupported value {value}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_render::config::{authored_feature_catalog, RendererContext};

    #[test]
    fn registers_exactly_the_render3d_catalog_features() {
        let mut registry = RenderFeatureConstructorRegistry::new();
        register_authored_feature_constructors(&mut registry);

        // Every catalog feature implemented by `acacia-render3d` has a
        // constructor, and no feature implemented by another package does.
        for descriptor in authored_feature_catalog() {
            let expected = descriptor.required_package == "acacia-render3d";
            assert_eq!(
                registry.contains(descriptor.feature_id),
                expected,
                "feature {} presence must match its acacia-render3d ownership",
                descriptor.feature_id
            );
        }

        // Ids the scripting FFI factory can build but the catalog omits (they are
        // engine-internal, not authorable) must NOT be registered here.
        for id in ["acacia::hiz_build", "acacia::ssr", "acacia::gpu_cull"] {
            assert!(
                !registry.contains(id),
                "{id} is not an authored catalog feature and must not be registered"
            );
        }
    }

    #[test]
    fn constructs_a_feature_from_empty_settings() {
        let mut registry = RenderFeatureConstructorRegistry::new();
        register_authored_feature_constructors(&mut registry);

        let feature = registry
            .construct(
                "acacia::opaque_unlit",
                &Table::new(),
                RendererContext::Standard,
            )
            .expect("opaque_unlit constructs from empty settings");
        assert_eq!(feature.id(), "acacia::opaque_unlit");
    }
}

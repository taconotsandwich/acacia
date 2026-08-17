//! Constructors for the authored post-processing features `acacia-post`
//! implements.
//!
//! [`register_authored_feature_constructors`] fills the world's
//! [`RenderFeatureConstructorRegistry`] with a constructor for every catalog
//! feature whose `required_package` is `acacia-post`. All of them are
//! dimension-neutral, so this registrar compiles without the `post3d` gate and a
//! 2D-only composition can construct them.

use acacia_binary::Table;
use acacia_render::config::settings::{
    setting_f32, setting_f32_in_range, setting_non_negative_f32, setting_u32, setting_u32_at_least,
};
use acacia_render::config::RenderFeatureConstructorRegistry;

use crate::{
    AntiAliasingConfig, AntiAliasingFeature, AntiAliasingMode, BloomConfig, BloomFeature,
    ColorGradingConfig, ColorGradingFeature, ColorGradingMode, CompositeFeature, TonemapConfig,
    TonemapFeature,
};

/// Register every `acacia-post` catalog feature's constructor into `registry`.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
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
    fn registers_exactly_the_post_catalog_features() {
        let mut registry = RenderFeatureConstructorRegistry::new();
        register_authored_feature_constructors(&mut registry);

        for descriptor in authored_feature_catalog() {
            let expected = descriptor.required_package == "acacia-post";
            assert_eq!(
                registry.contains(descriptor.feature_id),
                expected,
                "feature {} presence must match its acacia-post ownership",
                descriptor.feature_id
            );
        }
    }

    #[test]
    fn constructs_a_feature_from_empty_settings() {
        let mut registry = RenderFeatureConstructorRegistry::new();
        register_authored_feature_constructors(&mut registry);

        let feature = registry
            .construct("acacia::bloom", &Table::new(), RendererContext::Renderer3D)
            .expect("bloom constructs from empty settings");
        assert_eq!(feature.id(), "acacia::bloom");
    }
}

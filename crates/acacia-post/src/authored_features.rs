//! Constructors for the authored post-processing features `acacia-post`
//! implements.
//!
//! [`register_authored_feature_constructors`] fills the world's
//! [`RenderFeatureConstructorRegistry`] with a constructor for every catalog
//! feature whose `required_package` is `acacia-post`. All of them are
//! dimension-neutral, so this registrar compiles without the `post3d` gate and a
//! 2D-only composition can construct them.

use acacia_binary::Table;
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::config::settings::{
    setting_f32, setting_f32_in_range, setting_non_negative_f32, setting_u32, setting_u32_at_least,
};

use crate::{
    AcaciaAntiAliasingFeature, AcaciaBloomFeature, AcaciaColorGradingFeature, AcaciaCompositeFeature,
    AcaciaTonemapFeature, AntiAliasingConfig, AntiAliasingMode, BloomConfig, ColorGradingConfig, ColorGradingMode,
    TonemapConfig,
};

/// Register every `acacia-post` catalog feature's constructor into `registry`.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    registry.register("acacia::bloom", |settings, _context| {
        let config = BloomConfig {
            enabled: true,
            threshold: setting_non_negative_f32(settings, "threshold", BloomConfig::default().threshold)?,
            intensity: setting_non_negative_f32(settings, "intensity", BloomConfig::default().intensity)?,
            scatter: setting_f32_in_range(settings, "scatter", BloomConfig::default().scatter, 0.0, 1.0)?,
            max_iterations: setting_u32_at_least(settings, "max_iterations", BloomConfig::default().max_iterations, 1)?,
        };
        Ok(Box::new(AcaciaBloomFeature::with_config(config)))
    });
    registry.register("acacia::color_grading", |settings, _context| {
        let defaults = ColorGradingConfig::default();
        let mode = color_grading_mode_from_settings(settings)?;
        let config = ColorGradingConfig {
            mode,
            post_exposure: setting_f32(settings, "post_exposure", defaults.post_exposure)?,
            contrast: setting_f32(settings, "contrast", defaults.contrast)?,
            saturation: setting_f32(settings, "saturation", defaults.saturation)?,
            temperature: setting_f32(settings, "temperature", defaults.temperature)?,
            tint: setting_f32(settings, "tint", defaults.tint)?,
        };
        Ok(Box::new(AcaciaColorGradingFeature::with_config(config)))
    });
    registry.register("acacia::tonemap", |settings, _context| {
        Ok(Box::new(AcaciaTonemapFeature::with_config(TonemapConfig {
            contrast: setting_non_negative_f32(settings, "contrast", TonemapConfig::default().contrast)?,
        })))
    });
    registry.register("acacia::anti_aliasing", |settings, _context| {
        let defaults = AntiAliasingConfig::default();
        let mode = anti_aliasing_mode_from_settings(settings)?;
        let config = AntiAliasingConfig {
            mode,
            quality: setting_u32(settings, "quality", defaults.quality)?,
            sharpness: setting_non_negative_f32(settings, "sharpness", defaults.sharpness)?,
        };
        Ok(Box::new(AcaciaAntiAliasingFeature::with_config(config)))
    });
    registry.register("acacia::composite", |_settings, _context| {
        Ok(Box::new(AcaciaCompositeFeature))
    });
}

/// Parse the `mode` setting into a [`ColorGradingMode`], rejecting unsupported
/// LUT grading. Ported verbatim from the scripting-FFI feature factory so the
/// registry path interprets authored color-grading modes identically.
fn color_grading_mode_from_settings(
    settings: &Table,
) -> Result<ColorGradingMode, Box<dyn std::error::Error + Send + Sync>> {
    match setting_u32(settings, "mode", 1)? {
        0 => Ok(ColorGradingMode::Off),
        1 => Ok(ColorGradingMode::Simple),
        2 => Err("setting \"mode\" uses unsupported LUT color grading".into()),
        value => Err(format!("setting \"mode\" must be 0 (Off) or 1 (Simple); got unsupported value {value}").into()),
    }
}

/// Parse the `mode` setting into an [`AntiAliasingMode`], rejecting unsupported
/// SMAA. Temporal anti-aliasing is its own feature, `acacia::temporal_anti_aliasing`.
fn anti_aliasing_mode_from_settings(
    settings: &Table,
) -> Result<AntiAliasingMode, Box<dyn std::error::Error + Send + Sync>> {
    match setting_u32(settings, "mode", 1)? {
        0 => Ok(AntiAliasingMode::None),
        1 => Ok(AntiAliasingMode::Fxaa),
        2 => Err("setting \"mode\" uses unsupported SMAA".into()),
        value => Err(format!("setting \"mode\" must be 0 (None) or 1 (Fxaa); got unsupported value {value}").into()),
    }
}

#[cfg(test)]
#[path = "tests/authored_features/mod.rs"]
mod tests;

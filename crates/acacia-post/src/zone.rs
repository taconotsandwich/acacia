//! The looks of the shared post effects that zones override for the cameras
//! they reach.
//!
//! A camera's renderer decides which of these effects it has and what they
//! cost. A zone on one of the camera's zone layers that reaches it switches
//! the ones it has on or off and tunes how they look. Each feature blends
//! the zones of the view it builds into its own settings, the way every
//! zone override blends, so the zones a camera is in mix by their weights.
//! A zone cannot add an effect the camera's renderer leaves out or
//! switches off.

#[cfg(feature = "post3d")]
mod camera;
#[cfg(feature = "post3d")]
pub use camera::{DepthOfFieldOverride, MotionBlurOverride};

use acacia_core::SettingOverride;
use acacia_ecs::World;
use acacia_render::CurrentRenderZones;
use acacia_zone::engine::install_zones;
use acacia_zone::{ZoneOverride, ZoneOverrideRegistry};

use crate::bloom::BloomConfig;
use crate::color_grading::{ColorGradingConfig, ColorGradingMode};
use crate::tonemap::TonemapConfig;

/// Registers the zone overrides of the post effects in `world`, so zone
/// profiles can hold them. Runs when the post package installs, once per
/// world.
pub(crate) struct ZoneOverrides;
impl ZoneOverrides {
    pub(crate) fn register(world: &mut World) {
        install_zones(world);
        let registry = world.resource::<ZoneOverrideRegistry>();
        if acacia_zone::engine::bind_zone_type(&registry, &BloomOverride::schema().type_name).is_ok() {
            return;
        }
        let batch = acacia_zone::engine::begin_zone_registration(&registry, "acacia-post").expect("post schema owner");
        batch.register::<BloomOverride>().expect("bloom schema");
        batch.register::<ColorGradingOverride>().expect("grading schema");
        batch.register::<TonemapOverride>().expect("tonemap schema");
        #[cfg(feature = "post3d")]
        {
            batch.register::<DepthOfFieldOverride>().expect("depth of field schema");
            batch.register::<MotionBlurOverride>().expect("motion blur schema");
        }
        batch.commit().expect("post schema registration");
    }
}

/// `base` with the zones of the view being built blended in. Outside a view,
/// or in a view with no zone query, it stays `base`. The override type binds
/// at the registry's current epoch, so a registration another package commits
/// later does not leave the zones unresolved.
pub(crate) fn in_view<T: ZoneOverride>(world: &World, base: T) -> T {
    let Some(zones) = CurrentRenderZones::current(world) else {
        return base;
    };
    acacia_zone::engine::zone_query_resolve_override(&zones.query, base.clone()).unwrap_or_else(|error| {
        tracing::warn!("post zone evaluation failed: {error}");
        base
    })
}

/// The bloom a zone sets, stored as `acacia.post.Bloom` in a zone profile.
/// `enabled` takes the zone's value once the zone's blend factor reaches
/// 0.5; the rest blend toward the zone's values by it. The number of blur
/// iterations is a cost, so it stays the renderer's.
#[derive(Debug, Clone, Copy, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.post.Bloom", resolve_mode = Ordered)]
#[non_exhaustive]
pub struct BloomOverride {
    /// Whether the view blooms.
    #[zone_field(blend = Step)]
    pub enabled: SettingOverride<bool>,
    /// The brightness above which light blooms.
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) })]
    pub threshold: SettingOverride<f32>,
    /// How much of the bloom is added to the image.
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) })]
    pub intensity: SettingOverride<f32>,
    /// A second scale on the bloom added, from 0 to 1.
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(1.0) })]
    pub scatter: SettingOverride<f32>,
}

impl BloomOverride {
    pub fn inherit(enabled: bool, threshold: f32, intensity: f32, scatter: f32) -> Self {
        Self {
            enabled: SettingOverride::inherit(enabled),
            threshold: SettingOverride::inherit(threshold),
            intensity: SettingOverride::inherit(intensity),
            scatter: SettingOverride::inherit(scatter),
        }
    }
    /// The override that sets nothing and holds `config`'s values.
    pub(crate) fn from_base(config: &BloomConfig) -> Self {
        Self {
            enabled: SettingOverride::inherit(config.enabled),
            threshold: SettingOverride::inherit(config.threshold),
            intensity: SettingOverride::inherit(config.intensity),
            scatter: SettingOverride::inherit(config.scatter),
        }
    }

    /// `config` with this override's values.
    pub(crate) fn applied_to(&self, config: BloomConfig) -> BloomConfig {
        BloomConfig {
            enabled: self.enabled.value,
            threshold: self.threshold.value,
            intensity: self.intensity.value,
            scatter: self.scatter.value,
            ..config
        }
    }

    /// This override with `enabled` set.
    #[must_use]
    pub fn with_enabled(mut self, enabled: SettingOverride<bool>) -> Self {
        self.enabled = enabled;
        self
    }

    /// This override with `threshold` set.
    #[must_use]
    pub fn with_threshold(mut self, threshold: SettingOverride<f32>) -> Self {
        self.threshold = threshold;
        self
    }

    /// This override with `intensity` set.
    #[must_use]
    pub fn with_intensity(mut self, intensity: SettingOverride<f32>) -> Self {
        self.intensity = intensity;
        self
    }

    /// This override with `scatter` set.
    #[must_use]
    pub fn with_scatter(mut self, scatter: SettingOverride<f32>) -> Self {
        self.scatter = scatter;
        self
    }
}

impl Default for BloomOverride {
    fn default() -> Self {
        Self::from_base(&BloomConfig::default())
    }
}

/// The colour grading a zone sets, stored as `acacia.post.ColorGrading` in a
/// zone profile. `enabled` takes the zone's value once the zone's blend
/// factor reaches 0.5; the rest blend toward the zone's values by it.
#[derive(Debug, Clone, Copy, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.post.ColorGrading", resolve_mode = Ordered)]
#[non_exhaustive]
pub struct ColorGradingOverride {
    /// Whether the view is graded.
    #[zone_field(blend = Step)]
    pub enabled: SettingOverride<bool>,
    /// Stops of exposure added before grading.
    #[zone_field(
        blend = Lerp,
        units = "stops",
        range = acacia_core::SettingRange { min: Some(-10.0), max: Some(10.0) }
    )]
    pub post_exposure: SettingOverride<f32>,
    /// Contrast around middle grey; 1 leaves it as it is.
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(4.0) })]
    pub contrast: SettingOverride<f32>,
    /// Colour saturation; 0 is grey and 1 leaves it as it is.
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(4.0) })]
    pub saturation: SettingOverride<f32>,
    /// White balance from cool (-1) to warm (1).
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(-1.0), max: Some(1.0) })]
    pub temperature: SettingOverride<f32>,
    /// White balance from magenta (-1) to green (1).
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(-1.0), max: Some(1.0) })]
    pub tint: SettingOverride<f32>,
}

impl ColorGradingOverride {
    pub fn inherit(
        enabled: bool,
        post_exposure: f32,
        contrast: f32,
        saturation: f32,
        temperature: f32,
        tint: f32,
    ) -> Self {
        Self {
            enabled: SettingOverride::inherit(enabled),
            post_exposure: SettingOverride::inherit(post_exposure),
            contrast: SettingOverride::inherit(contrast),
            saturation: SettingOverride::inherit(saturation),
            temperature: SettingOverride::inherit(temperature),
            tint: SettingOverride::inherit(tint),
        }
    }
    /// The override that sets nothing and holds `config`'s values.
    pub(crate) fn from_base(config: &ColorGradingConfig) -> Self {
        Self {
            enabled: SettingOverride::inherit(config.mode != ColorGradingMode::Off),
            post_exposure: SettingOverride::inherit(config.post_exposure),
            contrast: SettingOverride::inherit(config.contrast),
            saturation: SettingOverride::inherit(config.saturation),
            temperature: SettingOverride::inherit(config.temperature),
            tint: SettingOverride::inherit(config.tint),
        }
    }

    /// `config` with this override's values. Switched off, it grades in no
    /// mode; switched on, in `config`'s.
    pub(crate) fn applied_to(&self, config: ColorGradingConfig) -> ColorGradingConfig {
        ColorGradingConfig {
            mode: if self.enabled.value {
                config.mode
            } else {
                ColorGradingMode::Off
            },
            post_exposure: self.post_exposure.value,
            contrast: self.contrast.value,
            saturation: self.saturation.value,
            temperature: self.temperature.value,
            tint: self.tint.value,
        }
    }

    /// This override with `enabled` set.
    #[must_use]
    pub fn with_enabled(mut self, enabled: SettingOverride<bool>) -> Self {
        self.enabled = enabled;
        self
    }

    /// This override with `post_exposure` set.
    #[must_use]
    pub fn with_post_exposure(mut self, post_exposure: SettingOverride<f32>) -> Self {
        self.post_exposure = post_exposure;
        self
    }

    /// This override with `contrast` set.
    #[must_use]
    pub fn with_contrast(mut self, contrast: SettingOverride<f32>) -> Self {
        self.contrast = contrast;
        self
    }

    /// This override with `saturation` set.
    #[must_use]
    pub fn with_saturation(mut self, saturation: SettingOverride<f32>) -> Self {
        self.saturation = saturation;
        self
    }

    /// This override with `temperature` set.
    #[must_use]
    pub fn with_temperature(mut self, temperature: SettingOverride<f32>) -> Self {
        self.temperature = temperature;
        self
    }

    /// This override with `tint` set.
    #[must_use]
    pub fn with_tint(mut self, tint: SettingOverride<f32>) -> Self {
        self.tint = tint;
        self
    }
}

impl Default for ColorGradingOverride {
    fn default() -> Self {
        Self::from_base(&ColorGradingConfig::default())
    }
}

/// The tone mapping a zone sets, stored as `acacia.post.Tonemap` in a zone
/// profile. Its contrast blends toward the zone's by the zone's blend
/// factor. Tone mapping makes the image the display shows, so a zone cannot
/// switch it off.
#[derive(Debug, Clone, Copy, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.post.Tonemap", resolve_mode = Ordered)]
#[non_exhaustive]
pub struct TonemapOverride {
    /// Contrast around 0.5 before the tone curve; 1 leaves it as it is.
    #[zone_field(blend = Lerp)]
    pub contrast: SettingOverride<f32>,
}

impl TonemapOverride {
    pub fn inherit(contrast: f32) -> Self {
        Self {
            contrast: SettingOverride::inherit(contrast),
        }
    }
    /// The override that sets nothing and holds `config`'s values.
    pub(crate) fn from_base(config: &TonemapConfig) -> Self {
        Self {
            contrast: SettingOverride::inherit(config.contrast),
        }
    }

    /// `config` with this override's values.
    pub(crate) fn applied_to(&self, mut config: TonemapConfig) -> TonemapConfig {
        config.contrast = self.contrast.value;
        config
    }

    /// This override with `contrast` set.
    #[must_use]
    pub fn with_contrast(mut self, contrast: SettingOverride<f32>) -> Self {
        self.contrast = contrast;
        self
    }
}

impl Default for TonemapOverride {
    fn default() -> Self {
        Self::from_base(&TonemapConfig::default())
    }
}

// The tests evaluate zones of both dimensions.
#[cfg(test)]
#[path = "tests/zone/mod.rs"]
mod tests;

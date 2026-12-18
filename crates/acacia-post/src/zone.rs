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
use acacia_ecs::{Resource, World};
use acacia_render::CurrentRenderZones;
use acacia_zone::{ZoneOverride, ZoneOverrideRegistry, ZoneType, Zones};

use crate::bloom::BloomConfig;
use crate::color_grading::{ColorGradingConfig, ColorGradingMode};
use crate::tonemap::TonemapConfig;

#[derive(Clone)]
pub(crate) struct PostZoneBindings {
    bloom: ZoneType<BloomOverride>,
    color_grading: ZoneType<ColorGradingOverride>,
    tonemap: ZoneType<TonemapOverride>,
    #[cfg(feature = "post3d")]
    depth_of_field: ZoneType<DepthOfFieldOverride>,
    #[cfg(feature = "post3d")]
    motion_blur: ZoneType<MotionBlurOverride>,
}

impl Resource for PostZoneBindings {}

pub(crate) trait PostZoneType: ZoneOverride + Clone {
    fn cached_binding(bindings: &PostZoneBindings) -> &ZoneType<Self>;
}

impl PostZoneType for BloomOverride {
    fn cached_binding(bindings: &PostZoneBindings) -> &ZoneType<Self> {
        &bindings.bloom
    }
}

impl PostZoneType for ColorGradingOverride {
    fn cached_binding(bindings: &PostZoneBindings) -> &ZoneType<Self> {
        &bindings.color_grading
    }
}

impl PostZoneType for TonemapOverride {
    fn cached_binding(bindings: &PostZoneBindings) -> &ZoneType<Self> {
        &bindings.tonemap
    }
}

#[cfg(feature = "post3d")]
impl PostZoneType for DepthOfFieldOverride {
    fn cached_binding(bindings: &PostZoneBindings) -> &ZoneType<Self> {
        &bindings.depth_of_field
    }
}

#[cfg(feature = "post3d")]
impl PostZoneType for MotionBlurOverride {
    fn cached_binding(bindings: &PostZoneBindings) -> &ZoneType<Self> {
        &bindings.motion_blur
    }
}

/// Registers the zone overrides of the post effects in `world`, so zone
/// profiles can hold them. Runs when the post package installs.
pub(crate) struct ZoneOverrides;
impl ZoneOverrides {
    pub(crate) fn register(world: &mut World) {
        Zones::install(world);
        let bindings = {
            let registry = world.resource::<ZoneOverrideRegistry>();
            let batch = registry.begin_registration("acacia-post").expect("post schema owner");
            let bloom = batch.register::<BloomOverride>().expect("bloom schema");
            let color_grading = batch.register::<ColorGradingOverride>().expect("grading schema");
            let tonemap = batch.register::<TonemapOverride>().expect("tonemap schema");
            #[cfg(feature = "post3d")]
            let depth_of_field = batch.register::<DepthOfFieldOverride>().expect("depth of field schema");
            #[cfg(feature = "post3d")]
            let motion_blur = batch.register::<MotionBlurOverride>().expect("motion blur schema");
            batch.commit().expect("post schema registration");
            PostZoneBindings {
                bloom,
                color_grading,
                tonemap,
                #[cfg(feature = "post3d")]
                depth_of_field,
                #[cfg(feature = "post3d")]
                motion_blur,
            }
        };
        world.insert_resource(bindings);
    }
}

/// `base` with the zones of the view being built blended in. Outside a view,
/// or in a view with no zone query, it stays `base`.
pub(crate) fn in_view<T: PostZoneType>(world: &World, base: T) -> T {
    let Some(zones) = CurrentRenderZones::current(world) else {
        return base;
    };
    let binding = world
        .get_resource::<PostZoneBindings>()
        .map(|bindings| T::cached_binding(&bindings).clone())
        .or_else(|| {
            world
                .get_resource::<ZoneOverrideRegistry>()
                .and_then(|registry| registry.register().ok())
        });
    match binding {
        Some(binding) => zones.evaluate(&binding, base.clone(), None).unwrap_or_else(|error| {
            tracing::warn!("post zone evaluation failed: {error}");
            base
        }),
        None => base,
    }
}

/// The bloom a zone sets, stored as `acacia.post.Bloom` in a zone profile.
/// `enabled` takes the zone's value once the zone's blend factor reaches
/// 0.5; the rest blend toward the zone's values by it. The number of blur
/// iterations is a cost, so it stays the renderer's.
#[derive(Debug, Clone, Copy, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.post.Bloom", resolve_mode = Ordered)]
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

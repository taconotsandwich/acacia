use acacia_core::SettingOverride;

use crate::{DepthOfFieldConfig, MotionBlurConfig};

/// Camera depth-of-field values in a zone. Radius is a fraction of view height.
#[derive(Debug, Clone, Copy, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.post.DepthOfField", resolve_mode = Ordered)]
#[non_exhaustive]
pub struct DepthOfFieldOverride {
    #[zone_field(blend = Step)]
    pub enabled: SettingOverride<bool>,
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) })]
    pub max_blur_radius: SettingOverride<f32>,
}

impl DepthOfFieldOverride {
    pub fn inherit(enabled: bool, max_blur_radius: f32) -> Self {
        Self {
            enabled: SettingOverride::inherit(enabled),
            max_blur_radius: SettingOverride::inherit(max_blur_radius),
        }
    }
    pub(crate) fn from_base(enabled: bool, config: DepthOfFieldConfig) -> Self {
        Self {
            enabled: SettingOverride::inherit(enabled),
            max_blur_radius: SettingOverride::inherit(config.max_blur_radius),
        }
    }
}

impl DepthOfFieldOverride {
    pub(crate) fn applied_to(self, config: DepthOfFieldConfig) -> Option<DepthOfFieldConfig> {
        let radius = self.max_blur_radius.value;
        (self.enabled.value
            && config.max_blur_radius.is_finite()
            && config.max_blur_radius > 0.0
            && radius.is_finite()
            && radius > 0.0)
            .then_some(DepthOfFieldConfig {
                max_blur_radius: radius.min(config.max_blur_radius),
            })
    }
}

impl Default for DepthOfFieldOverride {
    fn default() -> Self {
        Self::from_base(false, DepthOfFieldConfig::default())
    }
}

/// Camera motion-blur values in a zone. Reconstruction quality stays on the renderer.
#[derive(Debug, Clone, Copy, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.post.MotionBlur", resolve_mode = Ordered)]
#[non_exhaustive]
pub struct MotionBlurOverride {
    #[zone_field(blend = Step)]
    pub enabled: SettingOverride<bool>,
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(1.0) })]
    pub amount: SettingOverride<f32>,
    #[zone_field(blend = Lerp, range = acacia_core::SettingRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) })]
    pub max_blur_radius: SettingOverride<f32>,
}

impl MotionBlurOverride {
    pub fn inherit(enabled: bool, amount: f32, max_blur_radius: f32) -> Self {
        Self {
            enabled: SettingOverride::inherit(enabled),
            amount: SettingOverride::inherit(amount),
            max_blur_radius: SettingOverride::inherit(max_blur_radius),
        }
    }
    pub(crate) fn from_base(enabled: bool, config: MotionBlurConfig) -> Self {
        Self {
            enabled: SettingOverride::inherit(enabled),
            amount: SettingOverride::inherit(config.amount),
            max_blur_radius: SettingOverride::inherit(config.max_blur_radius),
        }
    }
}

impl MotionBlurOverride {
    pub(crate) fn applied_to(self, config: MotionBlurConfig) -> Option<MotionBlurConfig> {
        let radius = self.max_blur_radius.value;
        let amount = self.amount.value;
        (self.enabled.value
            && config.max_blur_radius.is_finite()
            && config.max_blur_radius > 0.0
            && radius.is_finite()
            && radius > 0.0
            && amount.is_finite()
            && amount > 0.0)
            .then_some(MotionBlurConfig {
                amount: amount.clamp(0.0, 1.0),
                max_blur_radius: radius.min(config.max_blur_radius),
                ..config
            })
    }
}

impl Default for MotionBlurOverride {
    fn default() -> Self {
        Self::from_base(false, MotionBlurConfig::default())
    }
}

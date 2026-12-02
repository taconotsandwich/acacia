use acacia_zone::ZoneValue;

use crate::{DepthOfFieldConfig, MotionBlurConfig};

/// Camera depth-of-field values in a zone. Radius is a fraction of view height.
#[derive(Debug, Clone, Copy, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.post.DepthOfField", resolve_mode = Ordered)]
pub struct DepthOfFieldOverride {
    #[zone_field(blend = Step)]
    pub enabled: ZoneValue<bool>,
    #[zone_field(blend = Lerp, range = acacia_zone::ZoneRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) })]
    pub max_blur_radius: ZoneValue<f32>,
}

impl DepthOfFieldOverride {
    pub fn inherit(enabled: bool, max_blur_radius: f32) -> Self {
        Self {
            enabled: ZoneValue::inherit(enabled),
            max_blur_radius: ZoneValue::inherit(max_blur_radius),
        }
    }
    pub(crate) fn from_base(enabled: bool, config: DepthOfFieldConfig) -> Self {
        Self {
            enabled: ZoneValue::inherit(enabled),
            max_blur_radius: ZoneValue::inherit(config.max_blur_radius),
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
pub struct MotionBlurOverride {
    #[zone_field(blend = Step)]
    pub enabled: ZoneValue<bool>,
    #[zone_field(blend = Lerp, range = acacia_zone::ZoneRange { min: Some(0.0), max: Some(1.0) })]
    pub amount: ZoneValue<f32>,
    #[zone_field(blend = Lerp, range = acacia_zone::ZoneRange { min: Some(0.0), max: Some(f64::from(f32::MAX)) })]
    pub max_blur_radius: ZoneValue<f32>,
}

impl MotionBlurOverride {
    pub fn inherit(enabled: bool, amount: f32, max_blur_radius: f32) -> Self {
        Self {
            enabled: ZoneValue::inherit(enabled),
            amount: ZoneValue::inherit(amount),
            max_blur_radius: ZoneValue::inherit(max_blur_radius),
        }
    }
    pub(crate) fn from_base(enabled: bool, config: MotionBlurConfig) -> Self {
        Self {
            enabled: ZoneValue::inherit(enabled),
            amount: ZoneValue::inherit(config.amount),
            max_blur_radius: ZoneValue::inherit(config.max_blur_radius),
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

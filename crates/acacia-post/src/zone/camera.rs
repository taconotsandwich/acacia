use acacia_zone::{ZoneOverride, ZoneParameters, ZoneValue};

use crate::{DepthOfFieldConfig, MotionBlurConfig};

/// Camera depth-of-field values in a zone. Radius is a fraction of view height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DepthOfFieldOverride {
    pub enabled: ZoneValue<bool>,
    pub max_blur_radius: ZoneValue<f32>,
}

impl DepthOfFieldOverride {
    pub fn inherit(enabled: bool, config: DepthOfFieldConfig) -> Self {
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
        Self::inherit(false, DepthOfFieldConfig::default())
    }
}

impl ZoneOverride for DepthOfFieldOverride {
    const TYPE_NAME: &'static str = "acacia.post.DepthOfField";

    fn parameters(parameters: &mut ZoneParameters<Self>) {
        parameters
            .step(
                "enabled",
                |value| &value.enabled,
                |value| &mut value.enabled,
            )
            .lerp(
                "max_blur_radius",
                |value| &value.max_blur_radius,
                |value| &mut value.max_blur_radius,
            );
    }
}

/// Camera motion-blur values in a zone. Reconstruction quality stays on the renderer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionBlurOverride {
    pub enabled: ZoneValue<bool>,
    pub amount: ZoneValue<f32>,
    pub max_blur_radius: ZoneValue<f32>,
}

impl MotionBlurOverride {
    pub fn inherit(enabled: bool, config: MotionBlurConfig) -> Self {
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
        Self::inherit(false, MotionBlurConfig::default())
    }
}

impl ZoneOverride for MotionBlurOverride {
    const TYPE_NAME: &'static str = "acacia.post.MotionBlur";

    fn parameters(parameters: &mut ZoneParameters<Self>) {
        parameters
            .step(
                "enabled",
                |value| &value.enabled,
                |value| &mut value.enabled,
            )
            .lerp("amount", |value| &value.amount, |value| &mut value.amount)
            .lerp(
                "max_blur_radius",
                |value| &value.max_blur_radius,
                |value| &mut value.max_blur_radius,
            );
    }
}

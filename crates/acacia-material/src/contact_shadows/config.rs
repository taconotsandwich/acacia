use acacia_core::SettingSchema;
use acacia_ecs::Resource;
use acacia_render::config::settings::{bool_field, f32_field, u32_field};

/// Screen-space contact-shadow ray settings, in metres except the step count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactShadowConfig {
    pub length: f32,
    pub max_distance: f32,
    pub steps: u32,
    pub thickness: f32,
    pub half_resolution: bool,
}

impl Resource for ContactShadowConfig {}

impl Default for ContactShadowConfig {
    fn default() -> Self {
        Self {
            length: 0.5,
            max_distance: 50.0,
            steps: 16,
            thickness: 0.1,
            half_resolution: true,
        }
    }
}

impl ContactShadowConfig {
    /// The schema of the contact-shadow feature's settings, named by
    /// `feature_id`.
    pub(crate) fn settings_schema(feature_id: &str) -> SettingSchema {
        SettingSchema::new(
            feature_id.to_owned(),
            vec![
                f32_field("length", 0.5, Some(0.0), None),
                f32_field("max_distance", 50.0, Some(0.0), None),
                f32_field("thickness", 0.1, Some(0.0), None),
                u32_field("steps", 16, 1, Some(64)),
                bool_field("half_resolution", true),
            ],
        )
        .expect("contact shadow settings schema")
    }

    pub(crate) fn sanitized(self) -> Self {
        let defaults = Self::default();
        let non_negative = |value: f32, default: f32| {
            if value.is_finite() { value.max(0.0) } else { default }
        };
        Self {
            length: non_negative(self.length, defaults.length),
            max_distance: non_negative(self.max_distance, defaults.max_distance),
            thickness: non_negative(self.thickness, defaults.thickness),
            steps: self.steps.clamp(1, 64),
            half_resolution: self.half_resolution,
        }
    }
}

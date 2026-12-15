use acacia_ecs::Resource;
use acacia_render::config::settings::{setting_bool, setting_f32, setting_u32};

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
    pub(crate) fn from_settings(settings: &acacia_binary::Table) -> Result<Self, String> {
        let defaults = Self::default();
        let config = (|| {
            Ok::<_, acacia_render::RenderSettingError>(Self {
                length: setting_f32(settings, "length", defaults.length)?,
                max_distance: setting_f32(settings, "max_distance", defaults.max_distance)?,
                steps: setting_u32(settings, "steps", defaults.steps)?,
                thickness: setting_f32(settings, "thickness", defaults.thickness)?,
                half_resolution: setting_bool(settings, "half_resolution", defaults.half_resolution)?,
            })
        })()
        .map_err(|error| error.to_string())?;
        for (name, value) in [
            ("length", config.length),
            ("max_distance", config.max_distance),
            ("thickness", config.thickness),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(format!("setting \"{name}\" must be finite and non-negative"));
            }
        }
        if !(1..=64).contains(&config.steps) {
            return Err("setting \"steps\" must be between 1 and 64".into());
        }
        Ok(config)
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

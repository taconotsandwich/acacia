use crate::backend::AudioBackendInternal;
use acacia_app::SettingsError;

use super::AudioConfig;

impl AudioConfig {
    pub(super) fn validate_ambisonic_order(&self) -> Result<(), SettingsError> {
        self.ambisonic_order
            .validate()
            .map_err(|error| SettingsError::InvalidValue {
                field: "ambisonic_order".into(),
                message: error.to_string(),
            })
    }
}

#[cfg(test)]
#[path = "../tests/config/output.rs"]
mod tests;

pub trait AudioConfigOutputInternal: Sized {
    fn select_output<T>(
        &self,
        open: impl FnMut(&Self) -> Result<T, String>,
    ) -> Result<(T, Self, Option<String>), String>;
}

impl AudioConfigOutputInternal for AudioConfig {
    fn select_output<T>(
        &self,
        mut open: impl FnMut(&Self) -> Result<T, String>,
    ) -> Result<(T, Self, Option<String>), String> {
        let mut error = match open(self) {
            Ok(output) => return Ok((output, self.clone(), None)),
            Err(error) => error,
        };
        // A mismatched backend/device pair is invalid configuration, not a
        // missing device that should silently change the application's route.
        if self.output_backend.is_some_and(|backend| {
            backend
                .validate_device(self.output_device.as_deref())
                .is_err()
        }) {
            return Err(error);
        }
        if self.output_device.is_some() {
            let default = self.default_output_config();
            match open(&default) {
                Ok(output) => return Ok((output, default, Some(error))),
                Err(default) => error = format!("{error}; default output also failed: {default}"),
            }
        }
        let selected = self
            .output_backend
            .or_else(|| {
                self.output_device
                    .as_deref()
                    .and_then(crate::AudioBackend::from_device_id)
            })
            .or_else(|| crate::AudioBackend::from_host(cpal::default_host().id()).ok());
        if let Some(backend) = self
            .output_fallback_backend
            .filter(|backend| Some(*backend) != selected)
        {
            let fallback = Self {
                output_backend: Some(backend),
                output_device: None,
                ..self.clone()
            };
            match open(&fallback) {
                Ok(output) => return Ok((output, fallback, Some(error))),
                Err(fallback) => {
                    error = format!("{error}; {} fallback also failed: {fallback}", backend.id())
                }
            }
        }
        Err(error)
    }
}

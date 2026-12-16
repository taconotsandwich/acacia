use std::fmt;

use crate::AudioBackend;
use crate::backend::AudioBackendInternal;
use acacia_app::SettingsError;

use super::AudioMixerSettings;

/// Failures collected while opening the requested output and any configured fallbacks.
#[derive(Debug)]
pub enum OutputSelectionError {
    Primary(Box<dyn std::error::Error + Send + Sync>),
    DefaultFailed {
        primary: Box<dyn std::error::Error + Send + Sync>,
        default: Box<dyn std::error::Error + Send + Sync>,
    },
    FallbackFailed {
        primary: Box<dyn std::error::Error + Send + Sync>,
        default: Option<Box<dyn std::error::Error + Send + Sync>>,
        backend: AudioBackend,
        fallback: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl fmt::Display for OutputSelectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Primary(primary) => write!(f, "{primary}"),
            Self::DefaultFailed { primary, default } => {
                write!(f, "{primary}; default output also failed: {default}")
            }
            Self::FallbackFailed {
                primary,
                default,
                backend,
                fallback,
            } => {
                write!(f, "{primary}")?;
                if let Some(default) = default {
                    write!(f, "; default output also failed: {default}")?;
                }
                write!(f, "; {} fallback also failed: {fallback}", backend.id())
            }
        }
    }
}

impl std::error::Error for OutputSelectionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Primary(primary) | Self::DefaultFailed { primary, .. } | Self::FallbackFailed { primary, .. } => {
                Some(primary.as_ref())
            }
        }
    }
}

impl AudioMixerSettings {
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

pub type SelectedOutput<T, C> = (T, C, Option<OutputSelectionError>);

pub trait AudioConfigOutputInternal: Sized {
    fn select_output<T>(
        &self,
        open: impl FnMut(&Self) -> Result<T, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<SelectedOutput<T, Self>, OutputSelectionError>;
}

impl AudioConfigOutputInternal for AudioMixerSettings {
    fn select_output<T>(
        &self,
        mut open: impl FnMut(&Self) -> Result<T, Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<SelectedOutput<T, Self>, OutputSelectionError> {
        let primary = match open(self) {
            Ok(output) => return Ok((output, self.clone(), None)),
            Err(error) => error,
        };
        // A mismatched backend/device pair is invalid configuration, not a
        // missing device that should silently change the application's route.
        if self
            .output_backend
            .is_some_and(|backend| backend.validate_device(self.output_device.as_deref()).is_err())
        {
            return Err(OutputSelectionError::Primary(primary));
        }
        let mut default_error = None;
        if self.output_device.is_some() {
            let default = self.default_output_config();
            match open(&default) {
                Ok(output) => return Ok((output, default, Some(OutputSelectionError::Primary(primary)))),
                Err(error) => default_error = Some(error),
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
                Ok(output) => {
                    let prior = match default_error {
                        Some(default) => OutputSelectionError::DefaultFailed { primary, default },
                        None => OutputSelectionError::Primary(primary),
                    };
                    return Ok((output, fallback, Some(prior)));
                }
                Err(fallback) => {
                    return Err(OutputSelectionError::FallbackFailed {
                        primary,
                        default: default_error,
                        backend,
                        fallback,
                    });
                }
            }
        }
        match default_error {
            Some(default) => Err(OutputSelectionError::DefaultFailed { primary, default }),
            None => Err(OutputSelectionError::Primary(primary)),
        }
    }
}

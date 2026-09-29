use crate::AudioError;

#[cfg(any(target_os = "ios", test))]
pub(crate) mod apple;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum AudioInputProcessingMode {
    /// Request processing off, without failing if the host cannot control it.
    #[default]
    Disabled,
    /// Request processing on, allowing capture without it.
    Preferred,
    /// Refuse capture unless the host confirms processing is on.
    Required,
    /// Refuse capture unless the host confirms processing is off.
    RequireDisabled,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioInputProcessingOptions {
    pub echo_cancellation: AudioInputProcessingMode,
    pub noise_suppression: AudioInputProcessingMode,
    pub automatic_gain_control: AudioInputProcessingMode,
}

/// Controls understood by the current capture backend. Availability on a
/// particular device is checked when it opens; these flags do not promise
/// that any processing is active.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioInputProcessingCapabilities {
    pub echo_cancellation: bool,
    pub noise_suppression: bool,
    pub automatic_gain_control: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
pub enum AudioInputProcessingState {
    /// The backend cannot report it, or capture is still opening.
    #[default]
    Unknown,
    Disabled,
    Enabled,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioInputProcessingStatus {
    pub echo_cancellation: AudioInputProcessingState,
    pub noise_suppression: AudioInputProcessingState,
    pub automatic_gain_control: AudioInputProcessingState,
}

impl AudioInputProcessingOptions {
    pub(super) fn validate_capabilities(
        self,
        capabilities: AudioInputProcessingCapabilities,
    ) -> Result<(), AudioError> {
        for (name, mode, supported) in [
            (
                "echo_cancellation",
                self.echo_cancellation,
                capabilities.echo_cancellation,
            ),
            (
                "noise_suppression",
                self.noise_suppression,
                capabilities.noise_suppression,
            ),
            (
                "automatic_gain_control",
                self.automatic_gain_control,
                capabilities.automatic_gain_control,
            ),
        ] {
            if matches!(
                mode,
                AudioInputProcessingMode::Required | AudioInputProcessingMode::RequireDisabled
            ) && !supported
            {
                return Err(AudioError::InvalidParameter {
                    name,
                    reason: "the capture backend cannot control this required setting",
                });
            }
        }
        Ok(())
    }

    #[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios", test))]
    pub(crate) fn verify(self, status: AudioInputProcessingStatus) -> Result<(), AudioError> {
        for (name, mode, actual) in [
            (
                "echo_cancellation",
                self.echo_cancellation,
                status.echo_cancellation,
            ),
            (
                "noise_suppression",
                self.noise_suppression,
                status.noise_suppression,
            ),
            (
                "automatic_gain_control",
                self.automatic_gain_control,
                status.automatic_gain_control,
            ),
        ] {
            let expected = match mode {
                AudioInputProcessingMode::Required => AudioInputProcessingState::Enabled,
                AudioInputProcessingMode::RequireDisabled => AudioInputProcessingState::Disabled,
                _ => continue,
            };
            if actual != expected {
                return Err(AudioError::InvalidParameter {
                    name,
                    reason: "the device did not confirm the required processing setting",
                });
            }
        }
        Ok(())
    }
}

pub(super) fn capabilities() -> Result<AudioInputProcessingCapabilities, AudioError> {
    #[cfg(target_arch = "wasm32")]
    {
        super::web::processing::capabilities()
    }
    #[cfg(all(target_os = "android", not(test)))]
    {
        super::android::capabilities()
    }
    #[cfg(target_os = "ios")]
    {
        Ok(super::ios::processing::capabilities())
    }
    #[cfg(all(
        not(target_arch = "wasm32"),
        not(target_os = "ios"),
        any(not(target_os = "android"), test)
    ))]
    {
        Ok(AudioInputProcessingCapabilities::default())
    }
}

/// A session-wide control must satisfy every capture's hard requirements.
#[cfg(any(target_os = "ios", test))]
pub(super) fn shared_echo_preference(
    modes: impl Iterator<Item = AudioInputProcessingMode>,
) -> Result<bool, AudioError> {
    use AudioInputProcessingMode::{Preferred, RequireDisabled, Required};
    let (mut prefer, mut required, mut forbidden) = (false, false, false);
    for mode in modes {
        prefer |= matches!(mode, Preferred | Required);
        required |= mode == Required;
        forbidden |= mode == RequireDisabled;
    }
    if required && forbidden {
        return Err(AudioError::InvalidParameter {
            name: "echo_cancellation",
            reason: "another input requires the opposite session-wide setting",
        });
    }
    Ok(prefer && !forbidden)
}

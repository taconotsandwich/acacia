use acacia_audio_core::AudioError;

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
#[non_exhaustive]
pub struct AudioInputProcessingOptions {
    pub echo_cancellation: AudioInputProcessingMode,
    pub noise_suppression: AudioInputProcessingMode,
    pub automatic_gain_control: AudioInputProcessingMode,
}

impl AudioInputProcessingOptions {
    /// Replaces [`Self::echo_cancellation`].
    pub fn with_echo_cancellation(mut self, echo_cancellation: AudioInputProcessingMode) -> Self {
        self.echo_cancellation = echo_cancellation;
        self
    }

    /// Replaces [`Self::noise_suppression`].
    pub fn with_noise_suppression(mut self, noise_suppression: AudioInputProcessingMode) -> Self {
        self.noise_suppression = noise_suppression;
        self
    }

    /// Replaces [`Self::automatic_gain_control`].
    pub fn with_automatic_gain_control(mut self, automatic_gain_control: AudioInputProcessingMode) -> Self {
        self.automatic_gain_control = automatic_gain_control;
        self
    }
}

/// Controls understood by the current capture backend. Availability on a
/// particular device is checked when it opens; these flags do not promise
/// that any processing is active.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct AudioInputProcessingCapabilities {
    pub echo_cancellation: bool,
    pub noise_suppression: bool,
    pub automatic_gain_control: bool,
}

impl AudioInputProcessingCapabilities {
    /// Replaces [`Self::echo_cancellation`].
    pub fn with_echo_cancellation(mut self, echo_cancellation: bool) -> Self {
        self.echo_cancellation = echo_cancellation;
        self
    }

    /// Replaces [`Self::noise_suppression`].
    pub fn with_noise_suppression(mut self, noise_suppression: bool) -> Self {
        self.noise_suppression = noise_suppression;
        self
    }

    /// Replaces [`Self::automatic_gain_control`].
    pub fn with_automatic_gain_control(mut self, automatic_gain_control: bool) -> Self {
        self.automatic_gain_control = automatic_gain_control;
        self
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum AudioInputProcessingState {
    /// The backend cannot report it, or capture is still opening.
    #[default]
    Unknown,
    Disabled,
    Enabled,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioInputProcessingStatus {
    pub echo_cancellation: AudioInputProcessingState,
    pub noise_suppression: AudioInputProcessingState,
    pub automatic_gain_control: AudioInputProcessingState,
}

impl AudioInputProcessingStatus {
    /// Replaces [`Self::echo_cancellation`].
    pub fn with_echo_cancellation(mut self, echo_cancellation: AudioInputProcessingState) -> Self {
        self.echo_cancellation = echo_cancellation;
        self
    }

    /// Replaces [`Self::noise_suppression`].
    pub fn with_noise_suppression(mut self, noise_suppression: AudioInputProcessingState) -> Self {
        self.noise_suppression = noise_suppression;
        self
    }

    /// Replaces [`Self::automatic_gain_control`].
    pub fn with_automatic_gain_control(mut self, automatic_gain_control: AudioInputProcessingState) -> Self {
        self.automatic_gain_control = automatic_gain_control;
        self
    }
}

impl AudioInputProcessingOptions {}

pub trait AudioInputProcessingOptionsInternal: Sized {
    fn validate_capabilities(self, capabilities: AudioInputProcessingCapabilities) -> Result<(), AudioError>;
}

impl AudioInputProcessingOptionsInternal for AudioInputProcessingOptions {
    fn validate_capabilities(self, capabilities: AudioInputProcessingCapabilities) -> Result<(), AudioError> {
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
}

pub trait AudioInputProcessingVerificationInternal: Sized {
    #[cfg(any(
        target_arch = "wasm32",
        target_os = "android",
        target_os = "ios",
        test,
        feature = "test-support"
    ))]
    fn verify(self, status: AudioInputProcessingStatus) -> Result<(), AudioError>;
}

impl AudioInputProcessingVerificationInternal for AudioInputProcessingOptions {
    #[cfg(any(
        target_arch = "wasm32",
        target_os = "android",
        target_os = "ios",
        test,
        feature = "test-support"
    ))]
    fn verify(self, status: AudioInputProcessingStatus) -> Result<(), AudioError> {
        for (name, mode, actual) in [
            ("echo_cancellation", self.echo_cancellation, status.echo_cancellation),
            ("noise_suppression", self.noise_suppression, status.noise_suppression),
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

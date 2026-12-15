use std::fmt;
use std::time::Duration;

use acacia_audio_core::AudioError;
use acacia_audio_mixer::AudioBackendError;
#[cfg(not(target_arch = "wasm32"))]
use acacia_audio_mixer::config::output::OutputSelectionError;

/// Failure when opening, switching, recovering, or changing the mode of an audio output.
#[derive(Debug)]
pub enum OutputError {
    Backend(AudioBackendError),
    #[cfg(not(target_arch = "wasm32"))]
    DeviceLookup(crate::devices::DeviceLookupError),
    #[cfg(target_arch = "wasm32")]
    NoDefaultDevice,
    DefaultConfig(cpal::Error),
    UnsupportedPcmConfig {
        requested_rate: u32,
        default_rate: u32,
    },
    NoCurrentFormatConfig,
    Stream(cpal::Error),
    StartStream(cpal::Error),
    InvalidConfig(Box<dyn std::error::Error + Send + Sync>),
    CurrentFormatReadFailed {
        primary: cpal::Error,
        fallback: Box<OutputError>,
    },
    CurrentFormatOpenFailed {
        primary: cpal::Error,
        fallback: cpal::Error,
    },
    BuildReplacementFailed(Box<OutputError>),
    Audio(AudioError),
    SessionChangedDuringOpen,
    StreamRetired,
    StreamFailedDuringStartup,
    StreamFailedDuringActivation,
    RendererPoisoned,
    ConsumerPoisoned,
    RenderWorkerUnavailable,
    SessionSuspended {
        operation: &'static str,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Owner(super::ThreadOwnerError),
    #[cfg(not(target_arch = "wasm32"))]
    OwnerStopped {
        operation: &'static str,
    },
    #[cfg(not(target_arch = "wasm32"))]
    RecoveryQueueFull,
    #[cfg(not(target_arch = "wasm32"))]
    RecoveryQueueDisconnected,
    #[cfg(not(target_arch = "wasm32"))]
    SwitchAndRestoreFailed {
        primary: Box<OutputError>,
        restore: Box<OutputError>,
    },
    #[cfg(not(target_arch = "wasm32"))]
    RecoveryFailed(Box<OutputSelectionError>),
    #[cfg(target_arch = "wasm32")]
    BrowserMainThreadRequired,
    #[cfg(target_arch = "wasm32")]
    BrowserRendererStopped,
    #[cfg(target_arch = "wasm32")]
    OwnerThreadRequired {
        operation: &'static str,
    },
    #[cfg(target_arch = "wasm32")]
    RealtimeModeRequired,
    Platform(String),
}

#[cfg(not(target_arch = "wasm32"))]
impl From<super::ThreadOwnerError> for OutputError {
    fn from(error: super::ThreadOwnerError) -> Self {
        Self::Owner(error)
    }
}

impl From<AudioBackendError> for OutputError {
    fn from(error: AudioBackendError) -> Self {
        Self::Backend(error)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<crate::devices::DeviceLookupError> for OutputError {
    fn from(error: crate::devices::DeviceLookupError) -> Self {
        Self::DeviceLookup(error)
    }
}

impl From<AudioError> for OutputError {
    fn from(error: AudioError) -> Self {
        Self::Audio(error)
    }
}

impl From<cpal::Error> for OutputError {
    fn from(error: cpal::Error) -> Self {
        Self::Stream(error)
    }
}

impl fmt::Display for OutputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(error) => write!(f, "{error}"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::DeviceLookup(error) => write!(f, "{error}"),
            #[cfg(target_arch = "wasm32")]
            Self::NoDefaultDevice => write!(f, "no default audio output device found"),
            Self::DefaultConfig(error) => write!(f, "failed to get default output config: {error}"),
            Self::UnsupportedPcmConfig {
                requested_rate,
                default_rate,
            } => write!(
                f,
                "output device has no supported PCM configuration at {requested_rate} Hz \
                 or its default rate {default_rate} Hz"
            ),
            Self::NoCurrentFormatConfig => {
                write!(f, "device has no supported PCM configuration at its current rate")
            }
            Self::Stream(error) => write!(f, "{error}"),
            Self::StartStream(error) => write!(f, "failed to start audio stream: {error}"),
            Self::InvalidConfig(error) => write!(f, "{error}"),
            Self::CurrentFormatReadFailed { primary, fallback } => {
                write!(f, "{primary}; reading the device's current format failed: {fallback}")
            }
            Self::CurrentFormatOpenFailed { primary, fallback } => {
                write!(f, "{primary}; the device's current format also failed: {fallback}")
            }
            Self::BuildReplacementFailed(error) => {
                write!(f, "failed to build replacement audio output: {error}")
            }
            Self::Audio(error) => write!(f, "{error}"),
            Self::SessionChangedDuringOpen => write!(f, "audio session changed while opening output"),
            Self::StreamRetired => write!(f, "audio output has been retired"),
            Self::StreamFailedDuringStartup => write!(f, "audio stream failed during startup"),
            Self::StreamFailedDuringActivation => write!(f, "audio stream failed during activation"),
            Self::RendererPoisoned => write!(f, "audio renderer failed"),
            Self::ConsumerPoisoned => write!(f, "audio output consumer failed"),
            Self::RenderWorkerUnavailable => write!(f, "audio render worker is unavailable"),
            Self::SessionSuspended { operation } => {
                write!(f, "cannot {operation} while the audio session is suspended")
            }
            #[cfg(not(target_arch = "wasm32"))]
            Self::Owner(error) => write!(f, "{error}"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::OwnerStopped { operation } => write!(f, "{operation}"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::RecoveryQueueFull => write!(f, "could not queue output recovery: channel is full"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::RecoveryQueueDisconnected => {
                write!(f, "could not queue output recovery: channel is disconnected")
            }
            #[cfg(not(target_arch = "wasm32"))]
            Self::SwitchAndRestoreFailed { primary, restore } => {
                write!(f, "{primary}; previous output also failed: {restore}")
            }
            #[cfg(not(target_arch = "wasm32"))]
            Self::RecoveryFailed(error) => write!(f, "{error}"),
            #[cfg(target_arch = "wasm32")]
            Self::BrowserMainThreadRequired => {
                write!(f, "audio output must be opened on the browser main thread")
            }
            #[cfg(target_arch = "wasm32")]
            Self::BrowserRendererStopped => {
                write!(f, "browser audio renderer stopped; restart the audio runtime")
            }
            #[cfg(target_arch = "wasm32")]
            Self::OwnerThreadRequired { operation } => {
                write!(f, "browser output {operation} requires its owner thread")
            }
            #[cfg(target_arch = "wasm32")]
            Self::RealtimeModeRequired => {
                write!(f, "select realtime output mode before changing the device")
            }
            Self::Platform(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for OutputError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Backend(error) => Some(error),
            #[cfg(not(target_arch = "wasm32"))]
            Self::DeviceLookup(error) => Some(error),
            Self::DefaultConfig(error) | Self::Stream(error) | Self::StartStream(error) => Some(error),
            Self::InvalidConfig(error) => Some(error.as_ref()),
            Self::CurrentFormatReadFailed { primary, .. } | Self::CurrentFormatOpenFailed { primary, .. } => {
                Some(primary)
            }
            Self::BuildReplacementFailed(error) => Some(error.as_ref()),
            Self::Audio(error) => Some(error),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Owner(error) => Some(error),
            #[cfg(not(target_arch = "wasm32"))]
            Self::SwitchAndRestoreFailed { primary, .. } => Some(primary.as_ref()),
            #[cfg(not(target_arch = "wasm32"))]
            Self::RecoveryFailed(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

/// Failure when probing the default audio output device.
#[derive(Debug)]
pub enum OutputProbeError {
    Open(OutputError),
    StreamErrorBeforeClockAdvance,
    ClockDidNotAdvance {
        timeout: Duration,
        initial_samples: u64,
    },
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    WebActivationRequired,
}

impl From<OutputError> for OutputProbeError {
    fn from(error: OutputError) -> Self {
        Self::Open(error)
    }
}

impl fmt::Display for OutputProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open(error) => write!(f, "default audio output device probe could not open and start: {error}"),
            Self::StreamErrorBeforeClockAdvance => write!(
                f,
                "default audio output device reported a stream error before its DSP clock advanced"
            ),
            Self::ClockDidNotAdvance {
                timeout,
                initial_samples,
            } => write!(
                f,
                "default audio output device DSP clock did not advance within {} ms \
                 (remained at {initial_samples} samples)",
                timeout.as_millis()
            ),
            #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
            Self::WebActivationRequired => write!(
                f,
                "default audio output device probe requires native stream startup; Web Audio requires user activation"
            ),
        }
    }
}

impl std::error::Error for OutputProbeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Open(error) => Some(error),
            _ => None,
        }
    }
}

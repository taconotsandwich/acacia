use std::time::Duration;

use acacia_audio_core::AudioError;
use acacia_audio_mixer::AudioBackendError;
#[cfg(not(target_arch = "wasm32"))]
use acacia_audio_mixer::config::output::OutputSelectionError;

/// Failure when opening, switching, recovering, or changing the mode of an audio output.
#[derive(Debug, thiserror::Error)]
pub enum OutputError {
    #[error("{0}")]
    Backend(#[from] AudioBackendError),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{0}")]
    DeviceLookup(#[from] crate::devices::DeviceLookupError),
    #[cfg(target_arch = "wasm32")]
    #[error("no default audio output device found")]
    NoDefaultDevice,
    #[error("failed to get default output config: {0}")]
    DefaultConfig(#[source] cpal::Error),
    #[error(
        "output device has no supported PCM configuration at {requested_rate} Hz \
         or its default rate {default_rate} Hz"
    )]
    UnsupportedPcmConfig { requested_rate: u32, default_rate: u32 },
    #[error("device has no supported PCM configuration at its current rate")]
    NoCurrentFormatConfig,
    #[error("{0}")]
    Stream(#[from] cpal::Error),
    #[error("failed to start audio stream: {0}")]
    StartStream(#[source] cpal::Error),
    #[error("{0}")]
    InvalidConfig(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("{primary}; reading the device's current format failed: {fallback}")]
    CurrentFormatReadFailed {
        #[source]
        primary: cpal::Error,
        fallback: Box<OutputError>,
    },
    #[error("{primary}; the device's current format also failed: {fallback}")]
    CurrentFormatOpenFailed {
        #[source]
        primary: cpal::Error,
        fallback: cpal::Error,
    },
    #[error("failed to build replacement audio output: {0}")]
    BuildReplacementFailed(#[source] Box<OutputError>),
    #[error("{0}")]
    Audio(#[from] AudioError),
    #[error("audio session changed while opening output")]
    SessionChangedDuringOpen,
    #[error("audio output has been retired")]
    StreamRetired,
    #[error("audio stream failed during startup")]
    StreamFailedDuringStartup,
    #[error("audio stream failed during activation")]
    StreamFailedDuringActivation,
    #[error("audio renderer failed")]
    RendererPoisoned,
    #[error("audio output consumer failed")]
    ConsumerPoisoned,
    #[error("audio render worker is unavailable")]
    RenderWorkerUnavailable,
    #[error("cannot {operation} while the audio session is suspended")]
    SessionSuspended { operation: &'static str },
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{0}")]
    Owner(#[from] super::ThreadOwnerError),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{operation}")]
    OwnerStopped { operation: &'static str },
    #[cfg(not(target_arch = "wasm32"))]
    #[error("could not queue output recovery: channel is full")]
    RecoveryQueueFull,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("could not queue output recovery: channel is disconnected")]
    RecoveryQueueDisconnected,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{primary}; previous output also failed: {restore}")]
    SwitchAndRestoreFailed {
        #[source]
        primary: Box<OutputError>,
        restore: Box<OutputError>,
    },
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{0}")]
    RecoveryFailed(#[source] Box<OutputSelectionError>),
    #[cfg(target_arch = "wasm32")]
    #[error("audio output must be opened on the browser main thread")]
    BrowserMainThreadRequired,
    #[cfg(target_arch = "wasm32")]
    #[error("browser audio renderer stopped; restart the audio runtime")]
    BrowserRendererStopped,
    #[cfg(target_arch = "wasm32")]
    #[error("browser output {operation} requires its owner thread")]
    OwnerThreadRequired { operation: &'static str },
    #[cfg(target_arch = "wasm32")]
    #[error("select realtime output mode before changing the device")]
    RealtimeModeRequired,
    #[error("{0}")]
    Platform(String),
}

/// Failure when probing the default audio output device.
#[derive(Debug, thiserror::Error)]
pub enum OutputProbeError {
    #[error("default audio output device probe could not open and start: {0}")]
    Open(#[from] OutputError),
    #[error("default audio output device reported a stream error before its DSP clock advanced")]
    StreamErrorBeforeClockAdvance,
    #[error(
        "default audio output device DSP clock did not advance within {} ms \
         (remained at {initial_samples} samples)",
        .timeout.as_millis()
    )]
    ClockDidNotAdvance { timeout: Duration, initial_samples: u64 },
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    #[error("default audio output device probe requires native stream startup; Web Audio requires user activation")]
    WebActivationRequired,
}

use std::num::{ParseIntError, TryFromIntError};

use acacia_audio_core::AudioError;

use crate::android::AndroidAudioError;
use crate::input::android_recovery::InputRecoveryError;

/// Failure when opening or running an Android capture.
#[derive(Debug, thiserror::Error)]
pub(super) enum AndroidInputError {
    #[error("{0}")]
    Android(#[from] AndroidAudioError),
    #[error("{0}")]
    Recovery(#[from] InputRecoveryError),
    #[error("{0}")]
    Audio(#[from] AudioError),
    #[error("cannot open capture while the audio session is suspended")]
    SessionSuspended,
    #[error("audio session was interrupted while opening capture")]
    SessionInterrupted,
    #[error("{0}")]
    InvalidDeviceId(#[source] cpal::Error),
    #[error("input device does not belong to Android audio")]
    ForeignDevice,
    #[error("invalid Android input device id")]
    InvalidDeviceNumber(#[source] ParseIntError),
    #[error("input device {device:?} is not present")]
    DeviceNotPresent { device: String },
    #[error("input device {device:?} refused routing")]
    RoutingRefused { device: String },
    #[error("Android did not route capture to {device:?}")]
    NotRouted { device: String },
    #[error("Android input route changed")]
    RouteChanged,
    #[error("Android capture supports selecting channel 0 or 1")]
    UnsupportedSourceChannel,
    #[error("Android input buffer_size must be at most 1048576 frames")]
    BufferSizeTooLarge,
    #[error("input sample rate exceeds Android's range")]
    SampleRateOutOfRange(#[source] TryFromIntError),
    #[error("Android input has no supported float format")]
    NoFloatFormat,
    #[error("Android input could not initialize AudioRecord")]
    RecordNotInitialized,
    #[error("Android input did not start recording")]
    RecordNotStarted,
    #[error("Android AudioRecord was invalidated")]
    RecordInvalidated,
    #[error("Android AudioRecord read failed ({code})")]
    ReadFailed { code: i32 },
    #[error("Android AudioRecord returned an invalid sample count")]
    InvalidSampleCount,
}

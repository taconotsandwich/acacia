use std::fmt;
use std::num::{ParseIntError, TryFromIntError};

use acacia_audio_core::AudioError;

use crate::android::AndroidAudioError;
use crate::input::android_recovery::InputRecoveryError;

/// Failure when opening or running an Android capture.
#[derive(Debug)]
pub(super) enum AndroidInputError {
    Android(AndroidAudioError),
    Recovery(InputRecoveryError),
    Audio(AudioError),
    SessionSuspended,
    SessionInterrupted,
    InvalidDeviceId(cpal::Error),
    ForeignDevice,
    InvalidDeviceNumber(ParseIntError),
    DeviceNotPresent { device: String },
    RoutingRefused { device: String },
    NotRouted { device: String },
    RouteChanged,
    UnsupportedSourceChannel,
    BufferSizeTooLarge,
    SampleRateOutOfRange(TryFromIntError),
    NoFloatFormat,
    RecordNotInitialized,
    RecordNotStarted,
    RecordInvalidated,
    ReadFailed { code: i32 },
    InvalidSampleCount,
}

impl fmt::Display for AndroidInputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Android(error) => write!(f, "{error}"),
            Self::Recovery(error) => write!(f, "{error}"),
            Self::Audio(error) => write!(f, "{error}"),
            Self::SessionSuspended => write!(f, "cannot open capture while the audio session is suspended"),
            Self::SessionInterrupted => write!(f, "audio session was interrupted while opening capture"),
            Self::InvalidDeviceId(error) => write!(f, "{error}"),
            Self::ForeignDevice => write!(f, "input device does not belong to Android audio"),
            Self::InvalidDeviceNumber(_) => write!(f, "invalid Android input device id"),
            Self::DeviceNotPresent { device } => write!(f, "input device {device:?} is not present"),
            Self::RoutingRefused { device } => write!(f, "input device {device:?} refused routing"),
            Self::NotRouted { device } => write!(f, "Android did not route capture to {device:?}"),
            Self::RouteChanged => write!(f, "Android input route changed"),
            Self::UnsupportedSourceChannel => write!(f, "Android capture supports selecting channel 0 or 1"),
            Self::BufferSizeTooLarge => write!(f, "Android input buffer_size must be at most 1048576 frames"),
            Self::SampleRateOutOfRange(_) => write!(f, "input sample rate exceeds Android's range"),
            Self::NoFloatFormat => write!(f, "Android input has no supported float format"),
            Self::RecordNotInitialized => write!(f, "Android input could not initialize AudioRecord"),
            Self::RecordNotStarted => write!(f, "Android input did not start recording"),
            Self::RecordInvalidated => write!(f, "Android AudioRecord was invalidated"),
            Self::ReadFailed { code } => write!(f, "Android AudioRecord read failed ({code})"),
            Self::InvalidSampleCount => write!(f, "Android AudioRecord returned an invalid sample count"),
        }
    }
}

impl std::error::Error for AndroidInputError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Android(error) => Some(error),
            Self::Recovery(error) => Some(error),
            Self::Audio(error) => Some(error),
            Self::InvalidDeviceId(error) => Some(error),
            Self::InvalidDeviceNumber(error) => Some(error),
            Self::SampleRateOutOfRange(error) => Some(error),
            Self::SessionSuspended
            | Self::SessionInterrupted
            | Self::ForeignDevice
            | Self::DeviceNotPresent { .. }
            | Self::RoutingRefused { .. }
            | Self::NotRouted { .. }
            | Self::RouteChanged
            | Self::UnsupportedSourceChannel
            | Self::BufferSizeTooLarge
            | Self::NoFloatFormat
            | Self::RecordNotInitialized
            | Self::RecordNotStarted
            | Self::RecordInvalidated
            | Self::ReadFailed { .. }
            | Self::InvalidSampleCount => None,
        }
    }
}

impl From<AndroidAudioError> for AndroidInputError {
    fn from(error: AndroidAudioError) -> Self {
        Self::Android(error)
    }
}

impl From<InputRecoveryError> for AndroidInputError {
    fn from(error: InputRecoveryError) -> Self {
        Self::Recovery(error)
    }
}

impl From<AudioError> for AndroidInputError {
    fn from(error: AudioError) -> Self {
        Self::Audio(error)
    }
}

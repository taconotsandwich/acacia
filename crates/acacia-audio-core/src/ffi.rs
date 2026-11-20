//! The C ABI of the core audio types: speaker layouts, mix matrices and the
//! memory reports, plus the argument and status helpers every audio crate's
//! exports share.

pub mod channels;
mod memory;
pub mod value;

/// The status a failed audio call returns, with the error's text left in the
/// managed side's error buffer.
pub fn status_from_audio_error(error: crate::AudioError) -> acacia_scripting_core::StatusCode {
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::error_buffer::set_last_error;

    let status = match &error {
        crate::AudioError::CommandQueueFull
        | crate::AudioError::NoVoiceSlot
        | crate::AudioError::MemoryBudget { .. } => StatusCode::PoolFull,
        crate::AudioError::Io(_)
        | crate::AudioError::UnsupportedFormat(_)
        | crate::AudioError::Decode(_)
        | crate::AudioError::SeekOutOfRange { .. }
        | crate::AudioError::InvalidBus(_)
        | crate::AudioError::InvalidEvent(_)
        | crate::AudioError::InvalidGraph(_)
        | crate::AudioError::InvalidClipMetadata
        | crate::AudioError::TooManyChannels { .. }
        | crate::AudioError::SampleRateRatioExceeded { .. }
        | crate::AudioError::InvalidParameter { .. }
        | crate::AudioError::Device(_)
        | crate::AudioError::DeviceLost(_)
        | crate::AudioError::InputPermission(_) => StatusCode::InvalidArgument,
    };
    set_last_error(&error.to_string());
    status
}

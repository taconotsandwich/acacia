use core::mem::MaybeUninit;

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, ArgError, Out};
use acacia_scripting_core::error_buffer::{report, set_last_error};

pub fn invalid(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

/// The audio name a script passed as `arg`: it must be nonempty.
pub fn name<'a>(arg: &'static str, text: Result<&'a str, ArgError>) -> Result<&'a str, StatusCode> {
    match text {
        Ok("") => Err(invalid("audio name must be nonempty UTF-8")),
        Ok(text) => Ok(text),
        Err(err) => Err(report(arg, err)),
    }
}

/// The audio name a script passed as `arg` that may be absent: an empty
/// name, a null pointer with length 0 included, stands for none.
pub fn optional_name<'a>(
    arg: &'static str,
    text: Result<&'a str, ArgError>,
) -> Result<Option<&'a str>, StatusCode> {
    match text {
        Ok("") => Ok(None),
        Ok(text) => Ok(Some(text)),
        Err(err) => Err(report(arg, err)),
    }
}

/// The output slot a script passed as `out`, refused when null.
pub fn output<T>(out: Out<'_, T>) -> Result<Out<'_, T>, StatusCode> {
    if out.is_null() {
        return Err(report("out", ArgError::Null { len: None }));
    }
    Ok(out)
}

/// Writes the successful `result` to `out`.
pub fn write<T>(out: Out<'_, T>, result: Result<T, StatusCode>) -> StatusCode {
    let out = match output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    match result {
        Ok(value) => {
            out.write(value);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Returns 1 with the value written to `out`, 0 when there is none, and -1
/// on failure.
pub fn write_optional<T>(out: Out<'_, T>, result: Result<Option<T>, StatusCode>) -> i32 {
    let Ok(out) = output(out) else {
        return -1;
    };
    match result {
        Ok(Some(value)) => {
            out.write(value);
            1
        }
        Ok(None) => 0,
        Err(_) => -1,
    }
}

/// Copies `value` into `out` when it fits, and returns its UTF-8 byte count,
/// or -1 when `out` is not a usable buffer.
pub fn copy_text(value: &str, out: Result<&mut [MaybeUninit<u8>], ArgError>) -> i32 {
    let out = match out {
        Ok(out) => out,
        Err(err) => {
            report("out", err);
            return -1;
        }
    };
    match i32::try_from(abi::copy_exact(out, value.as_bytes()).required) {
        Ok(len) => len,
        Err(_) => {
            invalid("audio text exceeds the ABI length limit");
            -1
        }
    }
}

/// The status a failed audio call returns, with the error's text left in the
/// managed side's error buffer.
pub fn status_from_audio_error(
    error: acacia_audio_core::AudioError,
) -> acacia_scripting_core::StatusCode {
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::error_buffer::set_last_error;

    let status = match &error {
        acacia_audio_core::AudioError::CommandQueueFull
        | acacia_audio_core::AudioError::NoVoiceSlot
        | acacia_audio_core::AudioError::MemoryBudget { .. } => StatusCode::PoolFull,
        acacia_audio_core::AudioError::Io(_)
        | acacia_audio_core::AudioError::UnsupportedFormat(_)
        | acacia_audio_core::AudioError::Decode(_)
        | acacia_audio_core::AudioError::SeekOutOfRange { .. }
        | acacia_audio_core::AudioError::InvalidBus(_)
        | acacia_audio_core::AudioError::InvalidEvent(_)
        | acacia_audio_core::AudioError::InvalidGraph(_)
        | acacia_audio_core::AudioError::InvalidClipMetadata
        | acacia_audio_core::AudioError::TooManyChannels { .. }
        | acacia_audio_core::AudioError::SampleRateRatioExceeded { .. }
        | acacia_audio_core::AudioError::InvalidParameter { .. }
        | acacia_audio_core::AudioError::Device(_)
        | acacia_audio_core::AudioError::DeviceLost(_)
        | acacia_audio_core::AudioError::InputPermission(_) => StatusCode::InvalidArgument,
    };
    set_last_error(&error.to_string());
    status
}

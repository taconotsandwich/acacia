use crate::ffi_types::FfiAudioErrorNumbers;
use core::cell::RefCell;
use core::mem::MaybeUninit;
use std::borrow::Cow;

use acacia_audio_core::AudioError;
use acacia_ffi_abi::{self as abi, ArgError, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{peek_last_error, report, set_last_error};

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
pub fn optional_name<'a>(arg: &'static str, text: Result<&'a str, ArgError>) -> Result<Option<&'a str>, StatusCode> {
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

/// What [`acacia_audio_last_error`] answers when the message in the error
/// buffer is not an audio error's.
const NO_AUDIO_ERROR: u8 = u8::MAX;

thread_local! {
    /// The last audio error this thread reported, beside the message it left
    /// in the error buffer.
    static REPORTED: RefCell<Option<(AudioError, String)>> = const { RefCell::new(None) };
}

/// The byte an `AudioError` variant crosses the C ABI as: the place its twin
/// has in C# `AudioError`. A variant keeps its byte for good, and a variant
/// added to the enum takes the next one.
pub(crate) fn code(error: &AudioError) -> u8 {
    match error {
        AudioError::MemoryBudget { .. } => 0,
        AudioError::UnsupportedFormat(_) => 1,
        AudioError::Decode(_) => 2,
        AudioError::SeekOutOfRange { .. } => 3,
        AudioError::IO(_) => 4,
        AudioError::NoVoiceSlot => 5,
        AudioError::InvalidBus(_) => 6,
        AudioError::InvalidClipMetadata => 7,
        AudioError::TooManyChannels { .. } => 8,
        AudioError::SampleRateRatioExceeded { .. } => 9,
        AudioError::CommandQueueFull => 10,
        AudioError::InvalidParameter { .. } => 11,
        AudioError::InvalidEvent(_) => 12,
        AudioError::InvalidGraph(_) => 13,
        AudioError::Device(_) => 14,
        AudioError::DeviceLost(_) => 15,
        AudioError::InputPermission(_) => 16,
    }
}

/// The status a failed audio call returns, with the error's text left in the
/// managed side's error buffer and its variant kept for
/// [`acacia_audio_last_error`].
pub fn status_from_audio_error(error: AudioError) -> StatusCode {
    let status = match &error {
        AudioError::CommandQueueFull | AudioError::NoVoiceSlot | AudioError::MemoryBudget { .. } => {
            StatusCode::PoolFull
        }
        AudioError::IO(_)
        | AudioError::UnsupportedFormat(_)
        | AudioError::Decode(_)
        | AudioError::SeekOutOfRange { .. }
        | AudioError::InvalidBus(_)
        | AudioError::InvalidEvent(_)
        | AudioError::InvalidGraph(_)
        | AudioError::InvalidClipMetadata
        | AudioError::TooManyChannels { .. }
        | AudioError::SampleRateRatioExceeded { .. }
        | AudioError::InvalidParameter { .. }
        | AudioError::Device(_)
        | AudioError::DeviceLost(_)
        | AudioError::InputPermission(_) => StatusCode::InvalidArgument,
    };
    let message = error.to_string();
    set_last_error(&message);
    REPORTED.set(Some((error, message)));
    status
}

/// The `AudioError` variant that the message in this thread's error buffer
/// was reported for, as the byte C# `AudioError` gives it, or 255 when an
/// audio error did not leave that message: another failure replaced it, or
/// the managed side took it. Reading the variant changes nothing, so the
/// managed side reads it before it takes the message.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| NO_AUDIO_ERROR, || reported(code).unwrap_or(NO_AUDIO_ERROR))
}

/// What `read` finds in the audio error that left the message in this
/// thread's error buffer.
fn reported<T>(read: impl FnOnce(&AudioError) -> T) -> Option<T> {
    REPORTED.with_borrow(|reported| match reported {
        Some((error, message)) if !message.is_empty() && *message == peek_last_error() => Some(read(error)),
        _ => None,
    })
}

/// The numbers of the error [`acacia_audio_last_error`] names. Changes
/// nothing, and writes zeros for an error that has none.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_last_error_numbers(out: Out<'_, FfiAudioErrorNumbers>) {
    acacia_ffi_abi::guard_or(
        || (),
        || {
            if !out.is_null() {
                out.write(reported(numbers).unwrap_or(NO_NUMBERS));
            }
        },
    );
}

const NO_NUMBERS: FfiAudioErrorNumbers = FfiAudioErrorNumbers {
    requested: 0,
    available: 0,
    ratio: 0.0,
    max_ratio: 0.0,
    choice: u8::MAX,
};

fn numbers(error: &AudioError) -> FfiAudioErrorNumbers {
    match *error {
        AudioError::MemoryBudget {
            category,
            requested,
            available,
        } => FfiAudioErrorNumbers {
            requested,
            available,
            choice: category.map_or(u8::MAX, |category| category as u8),
            ..NO_NUMBERS
        },
        AudioError::SeekOutOfRange { requested, total } => FfiAudioErrorNumbers {
            requested,
            available: total,
            ..NO_NUMBERS
        },
        AudioError::TooManyChannels { channels, max_channels } => FfiAudioErrorNumbers {
            requested: u64::from(channels),
            available: u64::from(max_channels),
            ..NO_NUMBERS
        },
        AudioError::SampleRateRatioExceeded { ratio, max_ratio } => FfiAudioErrorNumbers {
            ratio,
            max_ratio,
            ..NO_NUMBERS
        },
        AudioError::InputPermission(permission) => FfiAudioErrorNumbers {
            choice: crate::device::input::permission_code(permission),
            ..NO_NUMBERS
        },
        _ => NO_NUMBERS,
    }
}

/// The text of the error [`acacia_audio_last_error`] names: its own words, or
/// for a refused parameter the name as part 0 and the reason as part 1.
/// Returns the byte count, zero when there is no such text, and changes
/// nothing. An undersized buffer is left untouched.
///
/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_last_error_text(part: u8, out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard_or(
        || 0,
        || {
            // SAFETY: the caller passes `out` as null or writable for
            // `capacity` bytes, as this export's contract states.
            let Ok(out) = (unsafe { abi::query_out_slice(out, capacity) }) else {
                return 0;
            };
            reported(|error| {
                text(error, part).map_or(0, |text| {
                    i32::try_from(abi::copy_exact(out, text.as_bytes()).required).unwrap_or(0)
                })
            })
            .unwrap_or(0)
        },
    )
}

fn text(error: &AudioError, part: u8) -> Option<Cow<'_, str>> {
    Some(match (error, part) {
        (
            AudioError::UnsupportedFormat(text)
            | AudioError::Decode(text)
            | AudioError::InvalidBus(text)
            | AudioError::InvalidEvent(text)
            | AudioError::InvalidGraph(text)
            | AudioError::Device(text)
            | AudioError::DeviceLost(text),
            0,
        ) => Cow::Borrowed(text.as_str()),
        (AudioError::IO(error), 0) => Cow::Owned(error.to_string()),
        (AudioError::InvalidParameter { name, .. }, 0) => Cow::Borrowed(*name),
        (AudioError::InvalidParameter { reason, .. }, 1) => Cow::Borrowed(*reason),
        _ => return None,
    })
}

/// One error of the variant that crosses as `code`, for the tests on both
/// sides of the C ABI.
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) fn sample(code: u8) -> Option<AudioError> {
    use acacia_audio_core::GraphErrorInternal;

    Some(match code {
        0 => AudioError::MemoryBudget {
            category: Some(acacia_audio_core::AudioMemoryCategory::Streams),
            requested: 64,
            available: 16,
        },
        1 => AudioError::UnsupportedFormat("tracker module".into()),
        2 => AudioError::Decode("truncated frame".into()),
        3 => AudioError::SeekOutOfRange {
            requested: 96,
            total: 48,
        },
        4 => AudioError::IO(std::io::Error::other("disk unplugged")),
        5 => AudioError::NoVoiceSlot,
        6 => AudioError::InvalidBus("Ambience".into()),
        7 => AudioError::InvalidClipMetadata,
        8 => AudioError::TooManyChannels {
            channels: 32,
            max_channels: 18,
        },
        9 => AudioError::SampleRateRatioExceeded {
            ratio: 9.0,
            max_ratio: 8.0,
        },
        10 => AudioError::CommandQueueFull,
        11 => AudioError::InvalidParameter {
            name: "volume",
            reason: "must be finite",
        },
        12 => AudioError::InvalidEvent("unknown concurrency group".into()),
        13 => acacia_audio_core::GraphError::new(Some(3), Some("in"), "not connected").into(),
        14 => AudioError::Device("no output stream".into()),
        15 => AudioError::DeviceLost("headphones unplugged".into()),
        16 => AudioError::InputPermission(acacia_audio_core::AudioInputPermission::Denied),
        _ => return None,
    })
}

#[cfg(test)]
#[path = "tests/value.rs"]
mod tests;

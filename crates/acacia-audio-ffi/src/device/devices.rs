//! The device list exports: the managed twin of `AudioDevices`.
//!
//! Reads index into the list the cache holds. The cache only changes at
//! `EarlyUpdate` or on a refresh the script asks for, so a count and the
//! reads that follow it agree within a frame.

use std::time::Duration;

use crate::ffi_types::FfiAudioDeviceInfo;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource};

use super::{FFI_ERROR_BOOL, status_from_audio_error};
use crate::value;
use acacia_audio_core::AudioError;
use acacia_audio_io::{AudioDeviceInfo, AudioDeviceKind, AudioDevices};

fn read<T>(operation: impl FnOnce(&AudioDevices) -> T) -> Result<T, StatusCode> {
    match read_resource_optional::<AudioDevices, _>(operation) {
        Some(Some(value)) => Ok(value),
        _ => {
            set_last_error("AudioDevices resource or world not found");
            Err(StatusCode::InternalError)
        }
    }
}

fn change(operation: impl FnOnce(&mut AudioDevices) -> Result<(), AudioError>) -> StatusCode {
    match write_resource::<AudioDevices, _>(operation) {
        Ok(Ok(())) => StatusCode::Ok,
        Ok(Err(error)) => status_from_audio_error(error),
        Err(_) => {
            set_last_error("AudioDevices resource or world not found");
            StatusCode::InternalError
        }
    }
}
/// The entry at `index` of the list.
pub(crate) fn device(index: u32) -> Result<AudioDeviceInfo, StatusCode> {
    read(|devices| devices.list().into_iter().nth(index as usize))?
        .ok_or_else(|| value::invalid("audio device index is out of range"))
}

/// The managed code of a device kind, `AudioDeviceKind` in C#.
fn kind_code(kind: AudioDeviceKind) -> u8 {
    match kind {
        AudioDeviceKind::Input => 0,
        AudioDeviceKind::Output => 1,
    }
}

pub fn info(device: &AudioDeviceInfo) -> FfiAudioDeviceInfo {
    FfiAudioDeviceInfo {
        kind: kind_code(device.kind),
        is_default: u8::from(device.is_default),
        channels: device.channels.unwrap_or(0),
        sample_rate: device.sample_rate.unwrap_or(0),
        backend: device.backend as u8,
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_devices_count() -> i32 {
    acacia_scripting_core::abi::guard(|| match read(|devices| devices.list().len()) {
        Ok(count) => i32::try_from(count).unwrap_or_else(|_| {
            value::invalid("audio device count exceeds the ABI limit");
            -1
        }),
        Err(_) => -1,
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_devices_get(index: u32, out: Out<'_, FfiAudioDeviceInfo>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = device(index).map(|device| info(&device));
        value::write(out, result)
    })
}

/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_devices_get_id(index: u32, out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        match device(index) {
            Ok(device) => {
                // SAFETY: the caller passes `out` as null or writable for
                // `capacity` bytes, as this export's contract states.
                let out = unsafe { abi::query_out_slice(out, capacity) };
                value::copy_text(&device.id, out)
            }
            Err(_) => -1,
        }
    })
}

/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_devices_get_name(index: u32, out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        match device(index) {
            Ok(device) => {
                // SAFETY: the caller passes `out` as null or writable for
                // `capacity` bytes, as this export's contract states.
                let out = unsafe { abi::query_out_slice(out, capacity) };
                value::copy_text(&device.name, out)
            }
            Err(_) => -1,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_devices_get_generation(out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| value::write(out, read(AudioDevices::generation)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_devices_refresh() -> StatusCode {
    acacia_scripting_core::abi::guard(|| match read(AudioDevices::refresh) {
        Ok(Ok(())) => StatusCode::Ok,
        Ok(Err(error)) => status_from_audio_error(error),
        Err(status) => status,
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_devices_watch(interval_ms: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| change(|devices| devices.watch(Duration::from_millis(u64::from(interval_ms)))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_devices_unwatch() -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        change(|devices| {
            devices.unwatch();
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_devices_is_watching() -> u8 {
    acacia_scripting_core::abi::guard(|| read(|devices| u8::from(devices.is_watching())).unwrap_or(FFI_ERROR_BOOL))
}

#[cfg(test)]
#[path = "../tests/device/ffi_devices.rs"]
pub(crate) mod tests;

use crate::ffi_types::{FfiAudioDeviceInfo, FfiAudioDeviceListChange};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, Out};
use acacia_scripting_core::ffi::access::read_resource_optional;

use crate::device::devices;
use crate::value;
use acacia_audio_event::AudioEvents;
use acacia_audio_io::{AudioDeviceInfo, AudioDeviceListChange};

#[cfg(test)]
#[path = "../tests/events/ffi_device_changes.rs"]
pub(crate) mod tests;

fn change<T>(index: u32, read: impl FnOnce(&AudioDeviceListChange) -> T) -> Result<T, StatusCode> {
    read_resource_optional::<AudioEvents, _>(|events| events.polled_device_change(index).map(read))
        .flatten()
        .flatten()
        .ok_or_else(|| value::invalid("audio device change is outside the last notice batch"))
}

fn device(change_index: u32, side: u8, index: u32) -> Result<AudioDeviceInfo, StatusCode> {
    change(change_index, |change| {
        let list = match side {
            0 => &change.previous,
            1 => &change.current,
            _ => {
                return Err(value::invalid(
                    "device change side must be previous (0) or current (1)",
                ));
            }
        };
        list.get(index as usize)
            .cloned()
            .ok_or_else(|| value::invalid("device change entry is out of range"))
    })?
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_device_change_get(
    index: u32,
    out: Out<'_, FfiAudioDeviceListChange>,
) -> StatusCode {
    let result = change(index, |change| FfiAudioDeviceListChange {
        previous_generation: change.previous_generation,
        generation: change.generation,
        previous_count: change.previous.len() as u32,
        current_count: change.current.len() as u32,
    });
    value::write(out, result)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_device_change_get_device(
    change: u32,
    side: u8,
    index: u32,
    out: Out<'_, FfiAudioDeviceInfo>,
) -> StatusCode {
    let result = device(change, side, index).map(|entry| devices::info(&entry));
    value::write(out, result)
}

/// Text field 0 is the identifier; field 1 is the display name.
///
/// # Safety
/// `out` must be null or point to `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_device_change_get_device_text(
    change: u32,
    side: u8,
    index: u32,
    field: u8,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    let entry = match device(change, side, index) {
        Ok(entry) => entry,
        Err(_) => return -1,
    };
    let text = match field {
        0 => &entry.id,
        1 => &entry.name,
        _ => {
            value::invalid("device text field must be identifier (0) or name (1)");
            return -1;
        }
    };
    // SAFETY: the caller passes `out` as null or writable for `capacity`
    // bytes, as this export's contract states.
    let out = unsafe { abi::query_out_slice(out, capacity) };
    value::copy_text(text, out)
}

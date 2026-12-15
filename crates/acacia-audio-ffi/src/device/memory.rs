use crate::conversions::IntoFfi;
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use crate::ffi_types::{FfiAudioMemoryUsage, FfiAudioSampleMemory};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::access::read_resource;
use acacia_scripting_core::handle_ids::alloc_handle;

use super::status_from_audio_error;
use crate::value;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_audio_device::AudioState;

static HANDLES: OnceLock<Mutex<BTreeMap<u64, AudioMemory>>> = OnceLock::new();

fn handles() -> &'static Mutex<BTreeMap<u64, AudioMemory>> {
    HANDLES.get_or_init(Default::default)
}
pub(crate) fn resolve(handle: u64) -> Result<AudioMemory, StatusCode> {
    handles()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&handle)
        .cloned()
        .ok_or_else(|| value::invalid("unknown or released audio memory handle"))
}
pub(crate) fn insert(memory: AudioMemory) -> u64 {
    let handle = alloc_handle();
    handles()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(handle, memory);
    handle
}

/// Creates an independent budget for offline audio work. A null `out` is
/// refused without creating one.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_memory_create(out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        value::write(out, Ok(insert(AudioMemory::default())))
    })
}

/// Retains the current runtime's budget for use on other threads and after
/// runtime replacement. Releasing the handle leaves its admitted owners valid.
/// A null `out` is refused without retaining the budget.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_memory_from_runtime(out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        value::write(out, read_resource::<AudioState, _>(AudioState::memory).map(insert))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_memory_release(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let removed = handles()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&handle);
        if removed.is_some() {
            StatusCode::Ok
        } else {
            value::invalid("unknown or released audio memory handle")
        }
    })
}

fn category(raw: i32) -> Result<Option<AudioMemoryCategory>, StatusCode> {
    match raw {
        -1 => Ok(None),
        0 => Ok(Some(AudioMemoryCategory::Samples)),
        1 => Ok(Some(AudioMemoryCategory::Streams)),
        2 => Ok(Some(AudioMemoryCategory::Analysis)),
        3 => Ok(Some(AudioMemoryCategory::Recording)),
        4 => Ok(Some(AudioMemoryCategory::Dsp)),
        _ => Err(value::invalid("unknown audio memory category")),
    }
}

/// Category -1 selects the total.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_memory_usage(
    handle: u64,
    raw_category: i32,
    out: Out<'_, FfiAudioMemoryUsage>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result =
            category(raw_category).and_then(|category| resolve(handle).map(|memory| memory.usage(category).into_ffi()));
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_set_memory_limit(handle: u64, raw_category: i32, bytes: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        category(raw_category)
            .and_then(|category| {
                resolve(handle)?
                    .set_limit(category, bytes)
                    .map_err(status_from_audio_error)
            })
            .map_or_else(|status| status, |()| StatusCode::Ok)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_sample_memory(handle: u64, out: Out<'_, FfiAudioSampleMemory>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| value::write(out, resolve(handle).map(|memory| memory.samples().into_ffi())))
}

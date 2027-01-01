use super::{instance, mutate, read};
use crate::conversions::{FromFfi, IntoFfi};
use crate::events::status_from_audio_error;
use crate::ffi_types::FfiAudioConcurrencySettings;
use crate::value;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::engine::{owner_code, owner_from_code};
use acacia_audio_mixer::event::concurrency::AudioConcurrencySettings;
use acacia_ffi_abi::{self as abi, In, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

fn change(operation: impl FnOnce(&mut acacia_audio_device::AudioState) -> Result<(), AudioError>) -> StatusCode {
    match crate::write_audio(operation) {
        Ok(result) => result.map_or_else(status_from_audio_error, |()| StatusCode::Ok),
        Err(status) => {
            acacia_scripting_core::error_buffer::set_last_error("AudioState resource or world not found");
            status
        }
    }
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_concurrency_configure(
    name: *const u8,
    len: i32,
    settings: In<'_, FfiAudioConcurrencySettings>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let settings = match abi::required(settings) {
            Ok(settings) => *settings,
            Err(err) => return report("settings", err),
        };
        // SAFETY: the caller passes `name` as null or readable for `len` bytes,
        // as this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
            Ok(name) => name,
            Err(status) => return status,
        };
        let settings = match AudioConcurrencySettings::from_ffi(settings) {
            Ok(settings) => settings,
            Err(error) => return status_from_audio_error(error),
        };
        change(|audio| audio.configure_concurrency(name, settings))
    })
}

/// Returns 1 when configured, 0 when absent, and -1 on error.
///
/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_concurrency_get(
    name: *const u8,
    len: i32,
    out: Out<'_, FfiAudioConcurrencySettings>,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as null or readable for `len` bytes,
        // as this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
            Ok(name) => name,
            Err(_) => return -1,
        };
        value::write_optional(
            out,
            crate::device::status::read(|audio| audio.get_concurrency(name).map(IntoFfi::into_ffi)),
        )
    })
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_concurrency_remove(name: *const u8, len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as null or readable for `len` bytes,
        // as this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
            Ok(name) => name,
            Err(status) => return status,
        };
        change(|audio| audio.remove_concurrency(name))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_concurrency_owner(id: u32, owner: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        mutate(|events| events.set_concurrency_owner(AudioEventId::from_raw(id), owner_from_code(owner)))
    })
}

/// Writes the event's concurrency owner to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_concurrency_owner(id: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        value::write(
            out,
            read(|events| Ok(owner_code(instance(events, id)?.concurrency_owner()))),
        )
    })
}

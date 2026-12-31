use acacia_ffi_abi as abi;
use acacia_scripting_core::StatusCode;

use crate::device::voice::with_audio_state_mut;
use crate::value;

/// # Safety
/// `language` holds `len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_delivery_set_language(language: *const u8, len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `language` as readable for `len` bytes, as
        // this export's contract states.
        let language = match value::name("language", unsafe { abi::utf8(language, len) }) {
            Ok(language) => language,
            Err(status) => return status,
        };
        with_audio_state_mut(|audio| audio.set_language(language))
    })
}

/// Copies the selected language and returns its length, 0 when none was ever
/// selected and -1 without an audio world.
///
/// # Safety
/// `out` is null or points to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_delivery_get_language(out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        crate::read_audio(|audio| value::copy_text(audio.language().as_deref().unwrap_or(""), out)).unwrap_or(-1)
    })
}

#[cfg(test)]
#[path = "../../tests/events/ffi_delivery.rs"]
pub(crate) mod tests;

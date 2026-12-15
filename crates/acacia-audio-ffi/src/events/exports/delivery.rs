use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi;

use crate::device::voice::with_audio_state_mut;
use crate::value;

/// # Safety
/// `language` holds `len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_delivery_set_language(language: *const u8, len: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `language` as readable for `len` bytes, as
        // this export's contract states.
        let language = match value::name("language", unsafe { abi::utf8(language, len) }) {
            Ok(language) => language,
            Err(status) => return status,
        };
        with_audio_state_mut(|audio| audio.set_language(language))
    })
}

#[cfg(test)]
#[path = "../../tests/events/ffi_delivery.rs"]
pub(crate) mod tests;

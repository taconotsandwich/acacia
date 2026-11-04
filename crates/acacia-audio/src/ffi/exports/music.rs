use crate::AudioEventId;
use crate::ffi::event::mutate;
use crate::ffi::value;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi;

/// # Safety
/// `trigger` must be null or point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_music_post_trigger(
    event: u32,
    trigger: *const u8,
    len: i32,
) -> StatusCode {
    // SAFETY: the caller passes `trigger` as null or readable for `len` bytes,
    // as this export's contract states.
    let trigger = match value::name("trigger", unsafe { abi::utf8(trigger, len) }) {
        Ok(trigger) => trigger,
        Err(status) => return status,
    };
    mutate(|events| events.post_trigger(AudioEventId(event), trigger))
}

macro_rules! with_music_exports {
    ($($exports:tt)*) => {
        use music::acacia_audio_music_post_trigger;
        delivery::with_delivery_exports! {
            acacia_audio_music_post_trigger,
            $($exports)*
        }
    };
}
pub(super) use with_music_exports;

#[cfg(test)]
#[path = "../../tests/event/music_ffi.rs"]
mod tests;

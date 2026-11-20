use crate::AudioEventId;
use crate::event::TriggerStatus;
use crate::ffi::event::{mutate, read};
use crate::ffi::value;
use acacia_scripting_core::abi::{self, Out};
use acacia_scripting_core::{FfiAudioMusicTriggerStatus, StatusCode};

/// # Safety
/// `trigger` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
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

fn encode(status: &TriggerStatus) -> FfiAudioMusicTriggerStatus {
    FfiAudioMusicTriggerStatus {
        last_start_sample: status.last_start_sample.unwrap_or_default(),
        pending: u8::from(status.pending),
        has_last_start: u8::from(status.last_start_sample.is_some()),
        has_error: u8::from(status.error.is_some()),
    }
}

/// # Safety
/// `trigger` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_music_get_trigger_status(
    event: u32,
    trigger: *const u8,
    len: i32,
    out: Out<'_, FfiAudioMusicTriggerStatus>,
) -> StatusCode {
    // SAFETY: the caller passes `trigger` as null or readable for `len` bytes,
    // as this export's contract states.
    let trigger = match value::name("trigger", unsafe { abi::utf8(trigger, len) }) {
        Ok(trigger) => trigger,
        Err(status) => return status,
    };
    value::write(
        out,
        read(|events| events.trigger_status(AudioEventId(event), trigger))
            .map(|status| encode(&status)),
    )
}

/// # Safety
/// `trigger` must be null or point to `len` readable bytes. Non-null `out`
/// holds `capacity` bytes. Returns required UTF-8 bytes or -1.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_music_get_trigger_error(
    event: u32,
    trigger: *const u8,
    len: i32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    // SAFETY: the caller passes `trigger` as null or readable for `len` bytes,
    // as this export's contract states.
    let Ok(trigger) = value::name("trigger", unsafe { abi::utf8(trigger, len) }) else {
        return -1;
    };
    // SAFETY: the caller passes `out` as null or writable for `capacity`
    // bytes, as this export's contract states.
    let out = unsafe { abi::query_out_slice(out, capacity) };
    read(|events| events.trigger_status(AudioEventId(event), trigger)).map_or(-1, |status| {
        value::copy_text(status.error.as_deref().unwrap_or_default(), out)
    })
}

macro_rules! with_music_exports {
    ($($exports:tt)*) => {
        use music::{
            acacia_audio_music_get_trigger_error, acacia_audio_music_get_trigger_status,
            acacia_audio_music_post_trigger,
        };
        delivery::with_delivery_exports! {
            acacia_audio_music_post_trigger,
            acacia_audio_music_get_trigger_status,
            acacia_audio_music_get_trigger_error,
            $($exports)*
        }
    };
}
pub(super) use with_music_exports;

#[cfg(test)]
#[path = "../../tests/event/music_ffi.rs"]
mod tests;

use crate::ffi::event::{change, mutate, read};
use crate::ffi::value;
use crate::{AudioError, AudioEventId, AudioOwnerId};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, Out};

/// Registers a game object and writes its id to `out`. Fails once the owner
/// budget is reached. A null `out` is refused without registering one.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_sync_register_owner(out: Out<'_, u64>) -> StatusCode {
    let out = match value::output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    value::write(out, change(|events| Ok(events.register_audio_owner()?.0)))
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_sync_release_owner(owner: u64) -> StatusCode {
    mutate(|events| events.release_audio_owner(AudioOwnerId(owner)))
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_sync_owner_live(owner: u64) -> bool {
    read(|events| Ok(events.audio_owner_live(AudioOwnerId(owner)))).unwrap_or(false)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_sync_set_owner_budget(budget: u32) -> StatusCode {
    mutate(|events| events.set_audio_owner_budget(budget as usize))
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_sync_set_event_owner(event: u32, owner: u64) -> StatusCode {
    mutate(|events| events.set_audio_owner(AudioEventId(event), AudioOwnerId(owner)))
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_set_owner_parameter(
    owner: u64,
    name: *const u8,
    len: i32,
    value: f32,
) -> StatusCode {
    // SAFETY: the caller passes `name` as null or readable for `len` bytes,
    // as this export's contract states.
    let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
        Ok(name) => name,
        Err(status) => return status,
    };
    mutate(|events| events.set_owner_parameter(AudioOwnerId(owner), name, value))
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_get_owner_parameter(
    owner: u64,
    name: *const u8,
    len: i32,
) -> f32 {
    // SAFETY: the caller passes `name` as null or readable for `len` bytes,
    // as this export's contract states.
    let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
        Ok(name) => name,
        Err(_) => return f32::NAN,
    };
    read(|events| {
        events
            .owner_parameter(AudioOwnerId(owner), name)
            .ok_or_else(|| AudioError::InvalidEvent("unknown owner parameter".into()))
    })
    .unwrap_or(f32::NAN)
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_sync_clear_owner_parameter(
    owner: u64,
    name: *const u8,
    len: i32,
) -> StatusCode {
    // SAFETY: the caller passes `name` as null or readable for `len` bytes,
    // as this export's contract states.
    let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
        Ok(name) => name,
        Err(status) => return status,
    };
    mutate(|events| events.clear_owner_parameter(AudioOwnerId(owner), name))
}

macro_rules! with_sync_exports {
    ($($exports:tt)*) => {
        use sync::{
            acacia_audio_sync_clear_owner_parameter, acacia_audio_sync_get_owner_parameter,
            acacia_audio_sync_owner_live, acacia_audio_sync_register_owner,
            acacia_audio_sync_release_owner, acacia_audio_sync_set_event_owner,
            acacia_audio_sync_set_owner_budget, acacia_audio_sync_set_owner_parameter,
        };
        container::with_container_exports! {
            acacia_audio_sync_clear_owner_parameter,
            acacia_audio_sync_get_owner_parameter,
            acacia_audio_sync_owner_live,
            acacia_audio_sync_register_owner,
            acacia_audio_sync_release_owner,
            acacia_audio_sync_set_event_owner,
            acacia_audio_sync_set_owner_budget,
            acacia_audio_sync_set_owner_parameter,
            $($exports)*
        }
    };
}
pub(super) use with_sync_exports;

#[cfg(test)]
#[path = "../../tests/event/sync/ffi.rs"]
mod tests;

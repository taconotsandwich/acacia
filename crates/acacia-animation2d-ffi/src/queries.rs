use acacia_animation2d::{SpriteAnimator, engine};
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::checked_write::read_component;
use acacia_scripting_core::ffi::clock::write_clock_name;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use crate::{MISSING_SPRITE_ANIMATOR, SPRITE_ANIMATOR_OVERLAY};

/// Write `1` to `out` when a `LoopMode::Once` clip completed on the most
/// recent tick, `0` otherwise. Returns [`StatusCode::ComponentNotFound`] when
/// the entity has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_just_finished(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let e = acacia_core::Entity::from(entity);
        match read_component::<SpriteAnimator>(e, SPRITE_ANIMATOR_OVERLAY, MISSING_SPRITE_ANIMATOR) {
            Ok(player) => {
                out.write(u8::from(player.just_finished()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Write the currently-resolved frame index to `out`, or `-1` when the bound
/// animation has not finished loading. Returns
/// [`StatusCode::ComponentNotFound`] when the entity has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_current_frame(entity: FfiEntity, out: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let e = acacia_core::Entity::from(entity);
        match read_component::<SpriteAnimator>(e, SPRITE_ANIMATOR_OVERLAY, MISSING_SPRITE_ANIMATOR) {
            Ok(player) => {
                out.write(engine::animator_current_frame(&player).map_or(-1, |f| f as i32));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Write `1` to `out` while playback advances, `0` once it is paused,
/// stopped or finished. Returns [`StatusCode::ComponentNotFound`] when the
/// entity has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_is_playing(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let e = acacia_core::Entity::from(entity);
        match read_component::<SpriteAnimator>(e, SPRITE_ANIMATOR_OVERLAY, MISSING_SPRITE_ANIMATOR) {
            Ok(player) => {
                out.write(u8::from(player.is_playing()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Write the playhead time in seconds to `out`. Returns
/// [`StatusCode::ComponentNotFound`] when the entity has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_time(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let e = acacia_core::Entity::from(entity);
        match read_component::<SpriteAnimator>(e, SPRITE_ANIMATOR_OVERLAY, MISSING_SPRITE_ANIMATOR) {
            Ok(player) => {
                out.write(player.time());
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Write playback progress in `[0, 1]` to `out`, or `-1` while the bound
/// clip has not loaded or when it has no duration. Returns
/// [`StatusCode::ComponentNotFound`] when the entity has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_progress(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let e = acacia_core::Entity::from(entity);
        match read_component::<SpriteAnimator>(e, SPRITE_ANIMATOR_OVERLAY, MISSING_SPRITE_ANIMATOR) {
            Ok(player) => {
                out.write(engine::animator_progress(&player).unwrap_or(-1.0));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Write the clock name driving this entity's `SpriteAnimator` into `out_ptr`.
///
/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when non-empty.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_sprite_animator_get_clock(
    entity: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_len.is_null() {
            return report("out_len", ArgError::Null { len: None });
        }
        let e = acacia_core::Entity::from(entity);
        match read_component::<SpriteAnimator>(e, SPRITE_ANIMATOR_OVERLAY, MISSING_SPRITE_ANIMATOR) {
            Ok(player) => {
                // SAFETY: Caller guarantees `out_ptr` points to `out_cap` writable bytes.
                unsafe { write_clock_name(Some(engine::animator_clock_id(&player)), out_ptr, out_cap, out_len) }
            }
            Err(status) => status,
        }
    })
}

use acacia_animation2d::Animator2D;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_component_or_report};
use acacia_scripting_core::ffi::clock::write_clock_name;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

/// Write `1` to `out` when a `LoopMode::Once` clip completed on the most
/// recent tick, `0` otherwise. Returns [`StatusCode::ComponentNotFound`] when
/// the entity has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_just_finished(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let e = acacia_core::Entity::from(entity);
        write_component_or_report::<Animator2D, _>(e, "entity has no Animator2D", |player| {
            out.write(u8::from(player.just_finished()));
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

/// Write the currently-resolved frame index to `out`, or `-1` when the bound
/// animation has not finished loading. Returns
/// [`StatusCode::ComponentNotFound`] when the entity has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_current_frame(entity: FfiEntity, out: Out<'_, i32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let e = acacia_core::Entity::from(entity);
        write_component_or_report::<Animator2D, _>(e, "entity has no Animator2D", |player| {
            out.write(player.current_frame().map_or(-1, |f| f as i32));
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

/// Write the clock name driving this entity's `Animator2D` into `out_ptr`.
///
/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when non-empty.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_get_clock(
    entity: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_len.is_null() {
            return report("out_len", ArgError::Null { len: None });
        }
        let e = acacia_core::Entity::from(entity);
        match read_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(player) = world.get_component::<Animator2D>(e) else {
                set_last_error("entity has no Animator2D");
                return StatusCode::ComponentNotFound;
            };
            // SAFETY: Caller guarantees `out_ptr` points to `out_cap` writable bytes.
            unsafe { write_clock_name(Some(player.clock()), out_ptr, out_cap, out_len) }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

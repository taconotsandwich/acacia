use acacia_animation2d::Animator2D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};

/// Write `1` to `out` when a `LoopMode::Once` clip completed on the most
/// recent tick, `0` otherwise. Returns [`StatusCode::ComponentNotFound`] when
/// the entity has no player.
///
/// # Safety
///
/// `out` must point to at least one writable byte.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator2d_just_finished(
    entity: FfiEntity,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null just_finished output");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(player) = world.get_component::<Animator2D>(e) else {
            set_last_error("entity has no Animator2D");
            return StatusCode::ComponentNotFound;
        };
        unsafe {
            *out = u8::from(player.just_finished());
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write the currently-resolved frame index to `out`, or `-1` when the bound
/// animation has not finished loading. Returns
/// [`StatusCode::ComponentNotFound`] when the entity has no player.
///
/// # Safety
///
/// `out` must point to a writable `i32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator2d_current_frame(
    entity: FfiEntity,
    out: *mut i32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null current_frame output");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(player) = world.get_component::<Animator2D>(e) else {
            set_last_error("entity has no Animator2D");
            return StatusCode::ComponentNotFound;
        };
        let frame = player.current_frame().map_or(-1, |f| f as i32);
        unsafe {
            *out = frame;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

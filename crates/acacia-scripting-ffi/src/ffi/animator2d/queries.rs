use acacia_animation2d::Animator2D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_component_or_report;
use acacia_scripting_core::{FfiEntity, StatusCode};

/// Write `1` to `out` when a `LoopMode::Once` clip completed on the most
/// recent tick, `0` otherwise. Returns [`StatusCode::ComponentNotFound`] when
/// the entity has no player.
///
/// # Safety
///
/// `out` must point to at least one writable byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_just_finished(
    entity: FfiEntity,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null just_finished output");
        return StatusCode::InvalidArgument;
    }
    let e = acacia_core::Entity::from(entity);
    write_component_or_report::<Animator2D, _>(e, "entity has no Animator2D", |player| {
        unsafe {
            *out = u8::from(player.just_finished());
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

/// Write the currently-resolved frame index to `out`, or `-1` when the bound
/// animation has not finished loading. Returns
/// [`StatusCode::ComponentNotFound`] when the entity has no player.
///
/// # Safety
///
/// `out` must point to a writable `i32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_current_frame(
    entity: FfiEntity,
    out: *mut i32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null current_frame output");
        return StatusCode::InvalidArgument;
    }
    let e = acacia_core::Entity::from(entity);
    write_component_or_report::<Animator2D, _>(e, "entity has no Animator2D", |player| {
        let frame = player.current_frame().map_or(-1, |f| f as i32);
        unsafe {
            *out = frame;
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

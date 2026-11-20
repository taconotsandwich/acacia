use acacia_animation2d::Animator2D;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::ffi::access::write_component_or_report;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

/// Write `1` to `out` when a `LoopMode::Once` clip completed on the most
/// recent tick, `0` otherwise. Returns [`StatusCode::ComponentNotFound`] when
/// the entity has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_just_finished(
    entity: FfiEntity,
    out: Out<'_, u8>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    let e = acacia_core::Entity::from(entity);
    write_component_or_report::<Animator2D, _>(e, "entity has no Animator2D", |player| {
        out.write(u8::from(player.just_finished()));
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

/// Write the currently-resolved frame index to `out`, or `-1` when the bound
/// animation has not finished loading. Returns
/// [`StatusCode::ComponentNotFound`] when the entity has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_current_frame(
    entity: FfiEntity,
    out: Out<'_, i32>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    let e = acacia_core::Entity::from(entity);
    write_component_or_report::<Animator2D, _>(e, "entity has no Animator2D", |player| {
        out.write(player.current_frame().map_or(-1, |f| f as i32));
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

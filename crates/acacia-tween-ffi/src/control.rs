use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::ffi::access::write_world;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

/// Kill every live tween targeting `entity`. Returns `Ok` regardless of how
/// many were killed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_kill_all_for_entity(entity: FfiEntity) -> StatusCode {
    super::error::boundary(|| {
        write_world(|world| {
            acacia_tween::runtime::kill_all(world, entity.into());
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Write the number of currently-live tweens into `out_count`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_active_count(out_count: Out<'_, u32>) -> StatusCode {
    super::error::boundary(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        write_world(|world| {
            out_count.write(acacia_tween::runtime::active_count(world));
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

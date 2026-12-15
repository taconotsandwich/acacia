use super::playback::boundary;
use acacia_ffi_abi::ArgError;
use acacia_ffi_abi::Out;
use acacia_scripting_core::report;
use acacia_scripting_core::{StatusCode, ffi::access::write_world};

/// Begin a managed reset, retaining the native creation guard until reset_end.
/// Recursive reset reports started=0; the outer caller retains ownership.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_reset_begin(mut started: Out<'_, u8>) -> StatusCode {
    boundary(|| {
        if started.is_null() {
            return report("started", ArgError::Null { len: None });
        }
        started.reborrow().write(0);
        write_world(|world| {
            let value = acacia_tween::runtime::session::begin_reset(world);
            started.write(u8::from(value));
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_reset_end() -> StatusCode {
    boundary(|| {
        write_world(|world| {
            acacia_tween::runtime::session::end_reset(world);
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

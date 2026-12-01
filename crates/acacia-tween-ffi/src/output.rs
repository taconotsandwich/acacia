use super::error::{boundary, status};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{Out, raw_arc};
use acacia_scripting_core::{abi::ArgError, report};
use acacia_tween::{
    TweenError,
    output::{OutputState, registry},
};

/// Allocate retained output value storage without accessing an engine world.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_output_create(
    value_shape: u8,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
    mut lease: Out<'_, *mut u8>,
    mut id: Out<'_, u64>,
) -> StatusCode {
    boundary(|| {
        if lease.is_null() {
            return report("lease", ArgError::Null { len: None });
        }
        if id.is_null() {
            return report("id", ArgError::Null { len: None });
        }
        lease.reborrow().write(core::ptr::null_mut());
        id.reborrow().write(0);

        let Some(value) = crate::value_from_components(value_shape, [x, y, z, w]) else {
            return status(TweenError::InvalidValue);
        };
        let state = match OutputState::new(value) {
            Ok(value) => value,
            Err(error) => return status(error),
        };
        registry::register(&state);
        id.write(state.id);
        lease.write(acacia_scripting_core::abi::raw_arc::into_raw(state));
        StatusCode::Ok
    })
}

/// # Safety
/// `lease` is null or one live ownership from output_create, released exactly
/// once and never concurrently with use of that same ownership.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_output_release(lease: *mut u8) -> StatusCode {
    boundary(|| {
        // SAFETY: caller transfers at most one live Arc ownership from output_create.
        match unsafe { raw_arc::release::<OutputState>(lease) } {
            Ok(()) => StatusCode::Ok,
            Err(err) => report("lease", err),
        }
    })
}

#[cfg(test)]
#[path = "tests/output.rs"]
mod tests;

use std::sync::Arc;

use super::error::{boundary, status};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{ArgError, Out, SyncHandleTable};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;
use acacia_tween::{
    TweenError,
    output::{OutputState, registry},
};

static OUTPUTS: SyncHandleTable<Arc<OutputState>> = SyncHandleTable::new();

/// Allocate retained output value storage without accessing an engine world.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_output_create(
    value_shape: u8,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
    mut lease: Out<'_, u64>,
    mut id: Out<'_, u64>,
) -> StatusCode {
    boundary(|| {
        if lease.is_null() {
            return report("lease", ArgError::Null { len: None });
        }
        if id.is_null() {
            return report("id", ArgError::Null { len: None });
        }
        lease.reborrow().write(0);
        id.reborrow().write(0);

        let Some(value) = crate::value_from_components(value_shape, [x, y, z, w]) else {
            return status(TweenError::InvalidValue);
        };
        let state = match OutputState::new(value) {
            Ok(value) => value,
            Err(error) => return status(error),
        };
        registry::register(&state);
        let output_id = state.id;
        let Some(handle) = OUTPUTS.insert(state) else {
            return status(TweenError::CapacityExceeded);
        };
        id.write(output_id);
        lease.write(handle);
        StatusCode::Ok
    })
}

/// Release one output lease returned by `acacia_tween_output_create`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_output_release(lease: u64) -> StatusCode {
    boundary(|| {
        if lease == 0 {
            set_last_error("null tween output handle");
            return StatusCode::InvalidArgument;
        }
        if OUTPUTS.remove(lease).is_some() {
            StatusCode::Ok
        } else {
            set_last_error(&format!("tween output handle {lease} is not live"));
            StatusCode::InvalidHandle
        }
    })
}

#[cfg(test)]
#[path = "tests/output.rs"]
mod tests;

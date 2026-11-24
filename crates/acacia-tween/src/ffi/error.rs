use crate::TweenError;
use acacia_scripting_core::StatusCode;
use core::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};

thread_local! {
    static CURRENT: Cell<Option<TweenError>> = const { Cell::new(None) };
    static RETURNED: Cell<Option<TweenError>> = const { Cell::new(None) };
}

pub(super) fn boundary(operation: impl FnOnce() -> StatusCode) -> StatusCode {
    let parent = CURRENT.replace(None);
    let result = catch_unwind(AssertUnwindSafe(operation)).unwrap_or(StatusCode::InternalError);
    let error = CURRENT.replace(parent);
    RETURNED.set(
        if matches!(result, StatusCode::Ok | StatusCode::InternalError) {
            None
        } else {
            error.or(match result {
                StatusCode::InvalidArgument => Some(TweenError::InvalidValue),
                StatusCode::InvalidHandle => Some(TweenError::InvalidHandle),
                StatusCode::PoolFull => Some(TweenError::CapacityExceeded),
                StatusCode::ComponentNotFound => Some(TweenError::MissingBinding),
                _ => None,
            })
        },
    );
    result
}

pub(super) fn status(error: TweenError) -> StatusCode {
    CURRENT.set(Some(error));
    match error {
        TweenError::InvalidHandle => StatusCode::InvalidHandle,
        TweenError::CapacityExceeded => StatusCode::PoolFull,
        TweenError::MissingBinding => StatusCode::ComponentNotFound,
        _ => StatusCode::InvalidArgument,
    }
}

/// Domain error from the last completed tween ABI call on this thread. 255
/// means success or a bridge failure without a tween-domain error. Reading it
/// does not consume it. Nested calls preserve the outer operation's error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_last_error() -> u8 {
    RETURNED.get().map_or(255, |error| error as u8)
}

#[cfg(test)]
#[path = "../tests/ffi/error.rs"]
mod tests;

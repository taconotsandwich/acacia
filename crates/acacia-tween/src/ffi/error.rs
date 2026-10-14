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
mod tests {
    use super::*;

    #[test]
    fn domain_errors_survive_reentry_without_leaking_into_success_or_panics() {
        let result = boundary(|| {
            let outer = status(TweenError::InitializationMismatch);
            assert_eq!(
                boundary(|| status(TweenError::TypeMismatch)),
                StatusCode::InvalidArgument
            );
            assert_eq!(acacia_tween_last_error(), TweenError::TypeMismatch as u8);
            assert_eq!(boundary(|| StatusCode::Ok), StatusCode::Ok);
            assert_eq!(acacia_tween_last_error(), 255);
            outer
        });
        assert_eq!(result, StatusCode::InvalidArgument);
        assert_eq!(
            acacia_tween_last_error(),
            TweenError::InitializationMismatch as u8
        );
        assert_eq!(
            boundary(|| {
                status(TweenError::InvalidTime);
                panic!("bridge failure");
            }),
            StatusCode::InternalError
        );
        assert_eq!(acacia_tween_last_error(), 255);
        assert_eq!(
            boundary(|| status(TweenError::CapacityExceeded)),
            StatusCode::PoolFull
        );
        assert_eq!(
            acacia_tween_last_error(),
            TweenError::CapacityExceeded as u8
        );
    }

    #[test]
    fn error_detail_is_local_to_the_calling_thread() {
        boundary(|| status(TweenError::InvalidTime));
        std::thread::spawn(|| {
            assert_eq!(acacia_tween_last_error(), 255);
            boundary(|| status(TweenError::MissingBinding));
            assert_eq!(acacia_tween_last_error(), TweenError::MissingBinding as u8);
        })
        .join()
        .unwrap();
        assert_eq!(acacia_tween_last_error(), TweenError::InvalidTime as u8);
    }
}

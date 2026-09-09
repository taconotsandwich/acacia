use acacia_core::__private::panic::AssertUnwindSafe;

pub(super) fn guard<R>(operation: impl FnOnce() -> R) -> Result<R, ()> {
    match acacia_core::__private::panic::catch_unwind(AssertUnwindSafe(operation)) {
        Ok(value) => Ok(value),
        Err(payload) => {
            if let Err(nested) =
                acacia_core::__private::panic::catch_unwind(AssertUnwindSafe(|| drop(payload)))
            {
                // A panic payload may itself panic on drop. Do not let that
                // secondary payload re-enter user destruction outside the guard.
                core::mem::forget(nested);
            }
            Err(())
        }
    }
}

#[cfg(all(test, feature = "std"))]
#[path = "../tests/coroutine/containment.rs"]
mod tests;

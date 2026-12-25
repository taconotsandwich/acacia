use core::any::Any;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

pub type PanicPayload = Box<dyn Any + Send + 'static>;

/// Runs one step of a teardown whose other steps must run too: a panic of
/// `action` is kept in `failure`, unless an earlier step left one there. The
/// caller resumes it after the last step.
pub fn preserve_first_panic(failure: &mut Option<PanicPayload>, action: impl FnOnce()) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(action))
        && failure.is_none()
    {
        *failure = Some(payload);
    }
}

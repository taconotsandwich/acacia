use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::marker::PhantomData;

use crate::error_buffer::{peek_last_error, set_last_error};
use crate::status::StatusCode;

#[cfg(feature = "std")]
thread_local! {
    static COMMAND_STATUS_SCOPES: RefCell<Vec<CapturedCommandStatus>> = const { RefCell::new(Vec::new()) };
}

#[cfg(feature = "std")]
fn with_command_status_scopes<R>(f: impl FnOnce(&RefCell<Vec<CapturedCommandStatus>>) -> R) -> R {
    COMMAND_STATUS_SCOPES.with(f)
}

#[cfg(not(feature = "std"))]
/// With std off the buffer is process-global, not per thread, because the
/// no_std engine runs in one execution context.
static COMMAND_STATUS_SCOPES: acacia_core::__private::sync::Mutex<RefCell<Vec<CapturedCommandStatus>>> =
    acacia_core::__private::sync::Mutex::new(RefCell::new(Vec::new()));

#[cfg(not(feature = "std"))]
fn with_command_status_scopes<R>(f: impl FnOnce(&RefCell<Vec<CapturedCommandStatus>>) -> R) -> R {
    let guard = COMMAND_STATUS_SCOPES.lock();
    f(&guard)
}

struct CapturedCommandStatus {
    status: StatusCode,
    error: Option<String>,
}

/// Collect deferred command failures for an enclosing status-returning call.
#[doc(hidden)]
pub struct CommandStatusScope {
    active: bool,
    _not_send: PhantomData<Rc<()>>,
}

impl CommandStatusScope {
    pub fn enter() -> Self {
        with_command_status_scopes(|scopes| {
            scopes.borrow_mut().push(CapturedCommandStatus {
                status: StatusCode::Ok,
                error: None,
            });
        });
        Self {
            active: true,
            _not_send: PhantomData,
        }
    }

    pub fn capture(operation: impl FnOnce() -> StatusCode) -> StatusCode {
        let scope = Self::enter();
        scope.finish(operation())
    }

    pub fn finish(mut self, status: StatusCode) -> StatusCode {
        self.active = false;
        let captured = with_command_status_scopes(|scopes| {
            scopes.borrow_mut().pop().expect("command status scope stack underflow")
        });
        if status == StatusCode::Ok {
            if let Some(error) = captured.error {
                set_last_error(&error);
            }
            captured.status
        } else {
            status
        }
    }
}

impl Drop for CommandStatusScope {
    fn drop(&mut self) {
        if self.active {
            let popped = with_command_status_scopes(|scopes| scopes.borrow_mut().pop());
            debug_assert!(popped.is_some(), "command status scope stack underflow");
        }
    }
}

/// Report a queued command that failed as it applied, whose reason is the last
/// error. The call that queued it has returned, so without an enclosing scope
/// to take the failure, the log is the only place that can tell of it.
pub(super) fn report_queued_failure(status: StatusCode) {
    let error = peek_last_error();
    if with_command_status_scopes(|scopes| scopes.borrow().is_empty()) {
        #[cfg(feature = "managed")]
        tracing::error!("a queued script command failed ({status:?}): {error}");
    } else {
        record_command_failure(status, error);
    }
}

pub(super) fn record_command_failure(status: StatusCode, error: String) {
    with_command_status_scopes(|scopes| {
        let mut scopes = scopes.borrow_mut();
        match scopes.last_mut() {
            None => set_last_error(&error),
            Some(captured) if captured.status == StatusCode::Ok => {
                set_last_error(&error);
                captured.status = status;
                captured.error = Some(error);
            }
            Some(_) => {}
        }
    });
}

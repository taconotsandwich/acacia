use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::error_buffer::set_last_error;
use crate::status::StatusCode;

thread_local! {
    static COMMAND_STATUS_SCOPES: RefCell<Vec<CapturedCommandStatus>> = const { RefCell::new(Vec::new()) };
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
        COMMAND_STATUS_SCOPES.with(|scopes| {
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
        let captured = COMMAND_STATUS_SCOPES.with(|scopes| {
            scopes
                .borrow_mut()
                .pop()
                .expect("command status scope stack underflow")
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
            let popped = COMMAND_STATUS_SCOPES.with(|scopes| scopes.borrow_mut().pop());
            debug_assert!(popped.is_some(), "command status scope stack underflow");
        }
    }
}

pub(super) fn record_command_failure(status: StatusCode, error: String) {
    COMMAND_STATUS_SCOPES.with(|scopes| {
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

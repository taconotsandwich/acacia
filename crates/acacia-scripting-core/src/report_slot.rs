//! A process-wide slot for one managed failure message.
//!
//! Managed code reports a failure through an export before it returns a
//! failure code, and the host takes the message once the call returns. Each
//! export reads its buffer itself and hands the result here.

use std::sync::{Mutex, PoisonError};

use acacia_ffi_abi::ArgError;

pub(crate) struct ReportSlot {
    /// What the slot reports, as in "the {what} could not be read".
    what: &'static str,
    detail: Mutex<Option<String>>,
}

impl ReportSlot {
    pub(crate) const fn new(what: &'static str) -> Self {
        Self {
            what,
            detail: Mutex::new(None),
        }
    }

    /// Take the last reported message, if any.
    pub(crate) fn take(&self) -> Option<String> {
        self.detail
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Record the message managed code passed, replacing any earlier one. The
    /// message is trimmed, and a blank one clears the slot.
    pub(crate) fn record(&self, message: Result<&[u8], ArgError>) {
        let detail = match message {
            Ok(bytes) => String::from_utf8_lossy(bytes).trim().to_owned(),
            Err(error) => format!("the {} could not be read: {error}", self.what),
        };
        *self.detail.lock().unwrap_or_else(PoisonError::into_inner) =
            (!detail.is_empty()).then_some(detail);
    }
}

#[cfg(test)]
#[path = "tests/report_slot/mod.rs"]
mod tests;

//! Per-window clipboard exchange.
//!
//! Reading or writing the platform clipboard is asynchronous and can be
//! refused: a compositor hands the selection only to the focused window, a
//! browser only after a user gesture, and a backend may offer no clipboard at
//! all. So every exchange carries a request id, stays pending on the asking
//! window's [`WindowInputFrame`](crate::WindowInputFrame) until the backend
//! answers it, and is dropped when that window loses focus. An answer to a
//! request nobody is waiting for is discarded rather than delivered late into a
//! window that has moved on.

use std::collections::BTreeMap;

use crate::WindowError;

pub(crate) mod task;

use task::WindowClipboardPromise;

/// Identity of one clipboard exchange a window asked its backend for.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowClipboardRequestId(pub u64);

/// What the platform answered for one clipboard exchange.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowClipboardOutcome {
    /// A read returned this text.
    Text(String),
    /// A read found no text this window can paste.
    Empty,
    /// A write reached the platform clipboard.
    Written,
    /// The platform refused the exchange, or offers this window no clipboard.
    Unavailable,
}

/// One answered clipboard exchange.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowClipboardResult {
    pub request: WindowClipboardRequestId,
    pub outcome: WindowClipboardOutcome,
}

impl WindowClipboardResult {
    /// Text a read returned, if the platform returned any.
    pub fn text(&self) -> Option<&str> {
        match &self.outcome {
            WindowClipboardOutcome::Text(text) => Some(text),
            WindowClipboardOutcome::Empty | WindowClipboardOutcome::Written | WindowClipboardOutcome::Unavailable => {
                None
            }
        }
    }
}

/// The clipboard exchanges one window has outstanding, plus the answers that
/// arrived inside the current frame.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct WindowClipboardExchange {
    /// Each outstanding request, with the promise of the task that waits on
    /// its answer when a script asked for it.
    pending: BTreeMap<WindowClipboardRequestId, Option<WindowClipboardPromise>>,
    results: Vec<WindowClipboardResult>,
}

impl WindowClipboardExchange {
    /// Answers reported inside this frame, in arrival order.
    pub(crate) fn results(&self) -> &[WindowClipboardResult] {
        &self.results
    }

    pub(crate) fn is_pending(&self, request: WindowClipboardRequestId) -> bool {
        self.pending.contains_key(&request)
    }

    /// Drop the previous frame's answers, keeping what is still outstanding
    /// but the requests whose tasks have waited their frames out.
    pub(crate) fn begin_frame(&mut self) {
        self.results.clear();
        self.pending
            .retain(|_, promise| promise.as_mut().is_none_or(WindowClipboardPromise::wait_a_frame));
    }

    /// Wait for the answer to `request`, which settles `promise` when a
    /// script's task waits on it.
    pub(crate) fn expect(&mut self, request: WindowClipboardRequestId, promise: Option<WindowClipboardPromise>) {
        self.pending.insert(request, promise);
    }

    /// Take one answer. An answer this window is not waiting for -- already
    /// answered, dropped on focus loss, or asked for by another window -- is
    /// discarded.
    pub(crate) fn ingest(&mut self, result: &WindowClipboardResult) {
        let Some(promise) = self.pending.remove(&result.request) else {
            return;
        };
        if let Some(promise) = promise {
            promise.settle(Ok(result.outcome.clone()));
        }
        self.results.push(result.clone());
    }

    /// Abandon everything still outstanding, telling each task that waits why.
    /// A later answer finds no pending request and is discarded with it.
    pub(crate) fn lose_focus(&mut self) {
        for promise in std::mem::take(&mut self.pending).into_values().flatten() {
            promise.settle(Err(WindowError::ClipboardFocusLost));
        }
    }
}

#[cfg(test)]
#[path = "tests/clipboard/mod.rs"]
mod tests;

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

use std::collections::BTreeSet;

/// Identity of one clipboard exchange a window asked its backend for.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowClipboardRequestId(pub u64);

/// What the platform answered for one clipboard exchange.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    pending: BTreeSet<WindowClipboardRequestId>,
    results: Vec<WindowClipboardResult>,
}

impl WindowClipboardExchange {
    /// Answers reported inside this frame, in arrival order.
    pub(crate) fn results(&self) -> &[WindowClipboardResult] {
        &self.results
    }

    pub(crate) fn is_pending(&self, request: WindowClipboardRequestId) -> bool {
        self.pending.contains(&request)
    }

    /// Drop the previous frame's answers, keeping what is still outstanding.
    pub(crate) fn begin_frame(&mut self) {
        self.results.clear();
    }

    pub(crate) fn expect(&mut self, request: WindowClipboardRequestId) {
        self.pending.insert(request);
    }

    /// Take one answer. An answer this window is not waiting for -- already
    /// answered, dropped on focus loss, or asked for by another window -- is
    /// discarded.
    pub(crate) fn ingest(&mut self, result: &WindowClipboardResult) {
        if !self.pending.remove(&result.request) {
            return;
        }
        self.results.push(result.clone());
    }

    /// Abandon everything still outstanding. A later answer finds no pending
    /// request and is discarded with it.
    pub(crate) fn lose_focus(&mut self) {
        self.pending.clear();
    }
}

#[cfg(test)]
#[path = "tests/clipboard/mod.rs"]
mod tests;

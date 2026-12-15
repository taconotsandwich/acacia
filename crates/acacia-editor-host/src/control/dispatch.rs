use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use acacia_editor::protocol;

const PENDING: u8 = 0;
const RUNNING: u8 = 1;
const CANCELLED: u8 = 2;
const SHUTDOWN_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A queued request can be claimed once by its owner thread. Dropping the
/// caller's wait cancels work that has not started, including callbacks still
/// held in a native event queue during shutdown.
pub struct QueuedRequest {
    line: String,
    deadline: Instant,
    state: Arc<AtomicU8>,
    reply: mpsc::SyncSender<String>,
}

impl QueuedRequest {
    pub fn execute(self, handler: impl FnOnce(&str) -> String) {
        if Instant::now() >= self.deadline {
            self.state.store(CANCELLED, Ordering::SeqCst);
            return;
        }
        if self
            .state
            .compare_exchange(PENDING, RUNNING, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let _span = tracing::info_span!(target: "acacia::editor_host", "control_request").entered();
        let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handler(&self.line)))
            .unwrap_or_else(|_| protocol::session_error_json("live editor request panicked"));
        let _ = self.reply.send(response);
    }
}

struct PendingWait(Arc<AtomicU8>);

impl Drop for PendingWait {
    fn drop(&mut self) {
        let _ = self
            .0
            .compare_exchange(PENDING, CANCELLED, Ordering::SeqCst, Ordering::SeqCst);
    }
}

/// `post` only schedules native work. The host owns its deadline, cancellation,
/// response wait and shutdown policy. Work already running cannot be rolled
/// back by a transport timeout; that response explicitly leaves its outcome open.
pub fn dispatch_request(
    line: &str,
    stop: &AtomicBool,
    timeout: Duration,
    post: impl FnOnce(QueuedRequest) -> Result<(), Box<dyn std::error::Error + Send + Sync>>,
) -> String {
    if stop.load(Ordering::SeqCst) {
        return protocol::session_error_json("editor is shutting down");
    }
    let deadline = Instant::now() + timeout;
    let state = Arc::new(AtomicU8::new(PENDING));
    let _wait = PendingWait(Arc::clone(&state));
    let (tx, rx) = mpsc::sync_channel(1);
    if let Err(error) = post(QueuedRequest {
        line: line.to_owned(),
        deadline,
        state: Arc::clone(&state),
        reply: tx,
    }) {
        return protocol::session_error_json(&error.to_string());
    }
    loop {
        // Prefer an already completed response even if the waiting thread was
        // descheduled beyond the deadline.
        if let Ok(reply) = rx.try_recv() {
            return reply;
        }
        if stop.load(Ordering::SeqCst) {
            return protocol::session_error_json("editor is shutting down");
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            let started =
                state.compare_exchange(PENDING, CANCELLED, Ordering::SeqCst, Ordering::SeqCst) == Err(RUNNING);
            return protocol::session_error_json(if started {
                "editor request started but did not respond in time; its outcome is unknown"
            } else {
                "editor did not respond in time; queued request cancelled"
            });
        }
        match rx.recv_timeout(remaining.min(SHUTDOWN_POLL_INTERVAL)) {
            Ok(reply) => return reply,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return protocol::session_error_json("editor event loop disconnected");
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/control/dispatch.rs"]
mod tests;

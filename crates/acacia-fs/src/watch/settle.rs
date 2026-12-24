use std::{
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
    time::Instant,
};

use super::PendingEvents;

/// Raised when a batch reaches the channel or a waker is set.
#[derive(Default)]
pub(super) struct Signal {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    raised: bool,
    stopped: bool,
}

impl Signal {
    pub(super) fn raise(&self) {
        self.state.lock().expect("watch signal poisoned").raised = true;
        self.changed.notify_one();
    }

    fn stop(&self) {
        self.state.lock().expect("watch signal poisoned").stopped = true;
        self.changed.notify_one();
    }

    /// Sleep until the signal is raised or `until` comes. False once stopped.
    fn wait(&self, until: Option<Instant>) -> bool {
        let mut state = self.state.lock().expect("watch signal poisoned");
        loop {
            if state.stopped {
                return false;
            }
            if std::mem::take(&mut state.raised) {
                return true;
            }
            state = match until {
                None => self.changed.wait(state).expect("watch signal poisoned"),
                Some(until) => {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return true;
                    }
                    self.changed.wait_timeout(state, left).expect("watch signal poisoned").0
                }
            };
        }
    }
}

/// The thread that times the quiet period: it sleeps until a batch arrives
/// or the first held event can settle, and wakes the waker for what settled.
pub(super) struct Settler {
    signal: Arc<Signal>,
    thread: Option<JoinHandle<()>>,
}

impl Settler {
    pub(super) fn spawn(pending: Arc<Mutex<PendingEvents>>) -> std::io::Result<Self> {
        let signal = Arc::new(Signal::default());
        let raised = signal.clone();
        let thread = std::thread::Builder::new()
            .name("acacia-watch-settle".into())
            .spawn(move || run(&pending, &raised))?;
        Ok(Self {
            signal,
            thread: Some(thread),
        })
    }

    pub(super) fn signal(&self) -> &Arc<Signal> {
        &self.signal
    }
}

impl Drop for Settler {
    fn drop(&mut self) {
        self.signal.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(pending: &Mutex<PendingEvents>, signal: &Signal) {
    let mut due = None;
    while signal.wait(due) {
        let (next, waker) = {
            let mut pending = pending.lock().expect("watch queue poisoned");
            (pending.settle(Instant::now()), pending.announce())
        };
        if let Some(waker) = waker {
            waker.wake();
        }
        due = next;
    }
}

#[cfg(test)]
#[path = "../tests/watch/settle/mod.rs"]
mod tests;

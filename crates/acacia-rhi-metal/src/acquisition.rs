use std::{
    sync::Arc,
    task::{Poll, Waker},
    thread,
};

use acacia_rhi::{RhiError, RhiResult};
use parking_lot::{Condvar, Mutex};

#[cfg(test)]
#[path = "tests/acquisition/mod.rs"]
mod tests;

struct State<Q, T> {
    generation: u64,
    request: Option<(u64, Q)>,
    active: Option<u64>,
    result: Option<RhiResult<T>>,
    waker: Option<Waker>,
    stopped: bool,
}

struct Shared<Q, T> {
    state: Mutex<State<Q, T>>,
    changed: Condvar,
}

/// One blocking acquisition at a time, with a single latest-generation mailbox.
/// The worker never holds the mailbox lock while acquiring a drawable.
pub(crate) struct Acquisition<Q, T> {
    shared: Arc<Shared<Q, T>>,
}

impl<Q: Send + 'static, T: Send + 'static> Acquisition<Q, T> {
    pub(crate) fn new(
        mut acquire: impl FnMut(Q) -> RhiResult<T> + Send + 'static,
    ) -> RhiResult<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                generation: 0,
                request: None,
                active: None,
                result: None,
                waker: None,
                stopped: false,
            }),
            changed: Condvar::new(),
        });
        let worker = shared.clone();
        thread::Builder::new()
            .name("acacia-metal-acquire".into())
            .spawn(move || {
                loop {
                    let (generation, request) = {
                        let mut state = worker.state.lock();
                        while state.request.is_none() && !state.stopped {
                            worker.changed.wait(&mut state);
                        }
                        if state.stopped {
                            break;
                        }
                        let request = state.request.take().expect("request is present");
                        state.active = Some(request.0);
                        request
                    };
                    let result =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| acquire(request)))
                            .unwrap_or_else(|_| {
                                Err(RhiError::DeviceLost {
                                    reason: "Metal acquisition worker panicked".into(),
                                })
                            });
                    let mut state = worker.state.lock();
                    state.active = None;
                    if state.stopped {
                        break;
                    }
                    if generation == state.generation {
                        state.result = Some(result);
                        let waker = state.waker.take();
                        drop(state);
                        if let Some(waker) = waker {
                            waker.wake();
                        }
                    }
                }
            })
            .map_err(|error| RhiError::ResourceExhausted {
                reason: format!("Metal acquisition worker: {error}"),
            })?;
        Ok(Self { shared })
    }

    pub(crate) fn invalidate(&self) {
        let mut state = self.shared.state.lock();
        state.generation = state
            .generation
            .checked_add(1)
            .expect("surface generation exhausted");
        state.request = None;
        state.result = None;
        state.waker = None;
    }

    pub(crate) fn poll(&self, request: Q, waker: &Waker) -> RhiResult<Poll<T>> {
        let mut state = self.shared.state.lock();
        if state.stopped {
            return Err(RhiError::Surface(acacia_rhi::SurfaceIssue::Outdated));
        }
        if let Some(result) = state.result.take() {
            return result.map(Poll::Ready);
        }
        state.waker = Some(waker.clone());
        if state.request.is_none() {
            // While the current generation is active, repeated polls only update
            // its waker. An invalidation may queue the replacement configuration.
            if state.active != Some(state.generation) {
                state.request = Some((state.generation, request));
                self.shared.changed.notify_one();
            }
        }
        Ok(Poll::Pending)
    }
}

impl<Q, T> Acquisition<Q, T> {
    pub(crate) fn stop(&self) {
        let mut state = self.shared.state.lock();
        state.stopped = true;
        state.request = None;
        state.result = None;
        state.waker = None;
        self.shared.changed.notify_one();
        // No join on the application thread: an in-progress native call has its
        // normal timeout and the worker then releases its retained layer/target.
    }
}

impl<Q, T> Drop for Acquisition<Q, T> {
    fn drop(&mut self) {
        self.stop();
    }
}

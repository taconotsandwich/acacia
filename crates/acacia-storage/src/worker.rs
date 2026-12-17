//! The worker behind one store's async operations: a single thread that runs
//! them one at a time, in the order they started.

use std::any::Any;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use acacia_core::{PersistenceError, SaveTask, SaveTaskHandle};

type Job = Box<dyn FnOnce() + Send>;

/// How many failed writes a store keeps for its owner to take; past this,
/// the oldest are dropped.
pub(crate) const MAX_FAILED_WRITES: usize = 64;

/// What an operation does to the store. A failed write is also kept for
/// the store's owner, since a task that was dropped would hide it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Operation {
    Read,
    Write,
}

/// Where a store's operations run.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Runner {
    /// No operation has started yet, so no thread is running.
    Idle,
    /// The worker thread runs them.
    Thread,
    /// No thread can start, as on wasm32: each runs on the caller.
    Caller,
}

struct State {
    queue: VecDeque<Job>,
    runner: Runner,
    /// Operations started and finished since the store was built.
    started: u64,
    finished: u64,
    /// Set once the store is dropped: the thread ends when its queue is empty.
    store_dropped: bool,
    /// Failed writes, oldest first, until the owner takes them.
    failed_writes: VecDeque<PersistenceError>,
}

struct Shared {
    state: Mutex<State>,
    /// Signalled when a job is queued or the store is dropped.
    queued: Condvar,
    /// Signalled when a job finishes.
    finished: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn finish_one(&self) {
        self.lock().finished += 1;
        self.finished.notify_all();
    }

    fn record_failed_write(&self, error: PersistenceError) {
        let mut state = self.lock();
        if state.failed_writes.len() == MAX_FAILED_WRITES {
            state.failed_writes.pop_front();
        }
        state.failed_writes.push_back(error);
    }
}

/// One store's worker. Jobs run outside every lock, and a job that panics
/// fails its own task without stopping the worker.
pub(crate) struct Worker {
    shared: Arc<Shared>,
}

impl Worker {
    pub(crate) fn new() -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    queue: VecDeque::new(),
                    runner: Runner::Idle,
                    started: 0,
                    finished: 0,
                    store_dropped: false,
                    failed_writes: VecDeque::new(),
                }),
                queued: Condvar::new(),
                finished: Condvar::new(),
            }),
        }
    }

    /// Queue `work` behind every operation already started; its result
    /// arrives through the returned task.
    pub(crate) fn submit<T: Send + 'static>(
        &self,
        operation: Operation,
        work: impl FnOnce() -> Result<T, PersistenceError> + Send + 'static,
    ) -> SaveTask<T> {
        let outcome = Outcome::default();
        let job_outcome = outcome.clone();
        let shared = self.shared.clone();
        self.start(Box::new(move || {
            let result = catch_unwind(AssertUnwindSafe(work))
                .unwrap_or_else(|payload| Err(PersistenceError::WorkerPanicked(panic_message(payload.as_ref()))));
            if operation == Operation::Write
                && let Err(error) = &result
            {
                shared.record_failed_write(error.clone());
            }
            *lock(&job_outcome) = Some(result);
        }));
        SaveTask::from_handle(WorkerTask(outcome))
    }

    /// The failed writes kept since the last call, oldest first.
    pub(crate) fn take_failed_writes(&self) -> Vec<PersistenceError> {
        self.shared.lock().failed_writes.drain(..).collect()
    }

    fn start(&self, job: Job) {
        let mut state = self.shared.lock();
        state.started += 1;
        if state.runner == Runner::Idle {
            state.runner = spawn_thread(&self.shared);
        }
        if state.runner == Runner::Thread {
            state.queue.push_back(job);
            drop(state);
            self.shared.queued.notify_one();
        } else {
            drop(state);
            job();
            self.shared.finish_one();
        }
    }

    /// Wait until every operation started before this call has finished, or
    /// until `timeout` passes.
    pub(crate) fn flush(&self, timeout: Duration) -> Result<(), PersistenceError> {
        let mut state = self.shared.lock();
        let target = state.started;
        if state.finished >= target {
            return Ok(());
        }
        let deadline = Instant::now().checked_add(timeout);
        loop {
            let remaining = match deadline {
                Some(deadline) => deadline.saturating_duration_since(Instant::now()),
                None => Duration::MAX,
            };
            if remaining.is_zero() {
                let pending = usize::try_from(target - state.finished).unwrap_or(usize::MAX);
                return Err(PersistenceError::FlushTimedOut { pending });
            }
            state = self
                .shared
                .finished
                .wait_timeout(state, remaining)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
            if state.finished >= target {
                return Ok(());
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.shared.lock().store_dropped = true;
        self.shared.queued.notify_all();
    }
}

fn spawn_thread(shared: &Arc<Shared>) -> Runner {
    if cfg!(target_arch = "wasm32") {
        return Runner::Caller;
    }
    let thread_shared = shared.clone();
    match std::thread::Builder::new()
        .name("acacia-persistence".to_owned())
        .spawn(move || run_queue(&thread_shared))
    {
        Ok(_) => Runner::Thread,
        Err(_) => Runner::Caller,
    }
}

fn run_queue(shared: &Shared) {
    let mut state = shared.lock();
    loop {
        if let Some(job) = state.queue.pop_front() {
            drop(state);
            job();
            shared.finish_one();
            state = shared.lock();
        } else if state.store_dropped {
            return;
        } else {
            state = shared.queued.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&'static str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "a panic with a non-string payload".to_owned()
    }
}

/// Where a job leaves its operation's result for the task to take.
type Outcome<T> = Arc<Mutex<Option<Result<T, PersistenceError>>>>;

fn lock<T>(outcome: &Outcome<T>) -> MutexGuard<'_, Option<Result<T, PersistenceError>>> {
    outcome.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The task a job completes. Dropping it detaches the task: the operation
/// still runs.
struct WorkerTask<T>(Outcome<T>);

impl<T: Send + 'static> SaveTaskHandle<T> for WorkerTask<T> {
    fn is_done(&self) -> bool {
        lock(&self.0).is_some()
    }

    fn try_take(&mut self) -> Option<Result<T, PersistenceError>> {
        lock(&self.0).take()
    }
}

#[cfg(test)]
#[path = "tests/worker/mod.rs"]
pub(crate) mod tests;

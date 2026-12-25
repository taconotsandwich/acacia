//! The worker behind one store's async operations: a single thread that runs
//! them one at a time, in the order they started.

use std::any::Any;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use acacia_core::{PersistenceError, SaveTask, TaskHandle};
use web_time::Instant;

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
pub(crate) enum Runner {
    /// No operation has started yet, so no thread is running.
    Idle,
    /// The worker thread runs them.
    Thread,
    /// The thread could not start: each runs on the caller.
    Caller,
    /// There is no thread, as on wasm32: they wait in the queue, so that
    /// writes made in one frame merge, until a flush runs them on its caller.
    Deferred,
}

impl Runner {
    /// Where a store's operations run before its first one starts.
    pub(crate) const fn platform() -> Self {
        if cfg!(target_arch = "wasm32") {
            Self::Deferred
        } else {
            Self::Idle
        }
    }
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
    pub(crate) fn new(runner: Runner) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    queue: VecDeque::new(),
                    runner,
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
        let outcome = Outcome::new();
        let task = outcome.task();
        self.queue(operation, work, move |result| outcome.complete(result));
        task
    }

    /// Queue `work` behind every operation already started, and hand its
    /// result, or the panic it ended in, to `deliver`.
    pub(crate) fn queue<T>(
        &self,
        operation: Operation,
        work: impl FnOnce() -> Result<T, PersistenceError> + Send + 'static,
        deliver: impl FnOnce(Result<T, PersistenceError>) + Send + 'static,
    ) {
        let shared = self.shared.clone();
        self.start(Box::new(move || {
            let result = catch_unwind(AssertUnwindSafe(work))
                .unwrap_or_else(|payload| Err(PersistenceError::WorkerPanicked(panic_message(payload.as_ref()))));
            if operation == Operation::Write
                && let Err(error) = &result
            {
                shared.record_failed_write(error.clone());
            }
            deliver(result);
        }));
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
        } else if state.runner == Runner::Deferred {
            state.queue.push_back(job);
        } else {
            drop(state);
            job();
            self.shared.finish_one();
        }
    }

    /// Wait until every operation started before this call has finished, or
    /// until `timeout` passes. Where operations wait for a flush, this runs
    /// them, in order, and stops before the one that would start past the
    /// timeout.
    pub(crate) fn flush(&self, timeout: Duration) -> Result<(), PersistenceError> {
        let mut state = self.shared.lock();
        let target = state.started;
        if state.finished >= target {
            return Ok(());
        }
        let deadline = Instant::now().checked_add(timeout);
        if state.runner == Runner::Deferred {
            return self.run_deferred(state, target, deadline);
        }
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

impl Worker {
    fn run_deferred<'a>(
        &'a self,
        mut state: MutexGuard<'a, State>,
        target: u64,
        deadline: Option<Instant>,
    ) -> Result<(), PersistenceError> {
        while state.finished < target {
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                let pending = usize::try_from(target - state.finished).unwrap_or(usize::MAX);
                return Err(PersistenceError::FlushTimedOut { pending });
            }
            let Some(job) = state.queue.pop_front() else {
                break;
            };
            drop(state);
            job();
            self.shared.finish_one();
            state = self.shared.lock();
        }
        Ok(())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.shared.lock().store_dropped = true;
        self.shared.queued.notify_all();
    }
}

fn spawn_thread(shared: &Arc<Shared>) -> Runner {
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

/// Where a job leaves its operation's result for the tasks that wait on it.
pub(crate) struct Outcome<T>(Arc<Mutex<Option<Result<T, PersistenceError>>>>);

impl<T> Clone for Outcome<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Outcome<T> {
    pub(crate) fn new() -> Self {
        Self(Arc::new(Mutex::new(None)))
    }

    pub(crate) fn complete(&self, result: Result<T, PersistenceError>) {
        *self.lock() = Some(result);
    }

    fn lock(&self) -> MutexGuard<'_, Option<Result<T, PersistenceError>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T: Send + 'static> Outcome<T> {
    /// The one task that takes this result.
    fn task(&self) -> SaveTask<T> {
        acacia_core::engine::task_from_handle(TakenOutcome(self.clone()))
    }
}

impl<T: Clone + Send + 'static> Outcome<T> {
    /// One of the tasks that each take a copy of this result, as every save
    /// one write carries does.
    pub(crate) fn shared_task(&self) -> SaveTask<T> {
        acacia_core::engine::task_from_handle(CopiedOutcome(self.clone()))
    }
}

/// A task that takes its job's result. Dropping it detaches the task: the
/// operation still runs.
struct TakenOutcome<T>(Outcome<T>);

impl<T: Send + 'static> TaskHandle<T, PersistenceError> for TakenOutcome<T> {
    fn is_done(&self) -> bool {
        self.0.lock().is_some()
    }

    fn try_take(&mut self) -> Option<Result<T, PersistenceError>> {
        self.0.lock().take()
    }
}

/// A task that takes a copy of a result other tasks share.
struct CopiedOutcome<T>(Outcome<T>);

impl<T: Clone + Send + 'static> TaskHandle<T, PersistenceError> for CopiedOutcome<T> {
    fn is_done(&self) -> bool {
        self.0.lock().is_some()
    }

    fn try_take(&mut self) -> Option<Result<T, PersistenceError>> {
        self.0.lock().clone()
    }
}

#[cfg(test)]
#[path = "tests/worker/mod.rs"]
pub(crate) mod tests;

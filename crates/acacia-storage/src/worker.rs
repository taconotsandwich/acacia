//! The worker behind one store's async operations: a single thread that runs
//! them one at a time, in the order they started.

use std::any::Any;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use acacia_core::{PersistenceError, SaveTask, SaveTaskHandle};

type Job = Box<dyn FnOnce() + Send>;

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
        work: impl FnOnce() -> Result<T, PersistenceError> + Send + 'static,
    ) -> SaveTask<T> {
        let task = Arc::new(TaskState::default());
        let job_task = task.clone();
        self.start(Box::new(move || {
            let outcome = catch_unwind(AssertUnwindSafe(work))
                .unwrap_or_else(|payload| Err(PersistenceError::WorkerPanicked(panic_message(payload.as_ref()))));
            job_task.complete(outcome);
        }));
        SaveTask::from_handle(WorkerTask { state: task })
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

struct TaskState<T> {
    result: Mutex<Option<Result<T, PersistenceError>>>,
    completed: Condvar,
}

impl<T> Default for TaskState<T> {
    fn default() -> Self {
        Self {
            result: Mutex::new(None),
            completed: Condvar::new(),
        }
    }
}

impl<T> TaskState<T> {
    fn lock(&self) -> MutexGuard<'_, Option<Result<T, PersistenceError>>> {
        self.result.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn complete(&self, outcome: Result<T, PersistenceError>) {
        *self.lock() = Some(outcome);
        self.completed.notify_all();
    }
}

/// The task a job completes. Dropping or cancelling it detaches the task:
/// the operation still runs.
struct WorkerTask<T> {
    state: Arc<TaskState<T>>,
}

impl<T: Send + 'static> SaveTaskHandle<T> for WorkerTask<T> {
    fn is_complete(&self) -> bool {
        self.state.lock().is_some()
    }

    fn try_take(&mut self) -> Option<Result<T, PersistenceError>> {
        self.state.lock().take()
    }

    fn wait(self: Box<Self>) -> Result<T, PersistenceError> {
        let mut result = self.state.lock();
        loop {
            if let Some(outcome) = result.take() {
                return outcome;
            }
            result = self
                .state
                .completed
                .wait(result)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn cancel(self: Box<Self>) {}
}

#[cfg(test)]
#[path = "tests/worker/mod.rs"]
mod tests;

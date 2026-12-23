//! `WorkerPool`: a few threads that run jobs away from the thread that asks,
//! so a slow query or bake never holds up a frame.

use alloc::boxed::Box;
use alloc::format;
use alloc::sync::Arc;
use core::fmt;
use core::mem;
use core::num::NonZeroUsize;
use core::panic::AssertUnwindSafe;
use core::sync::atomic::{AtomicBool, Ordering};
use std::panic::catch_unwind;
use std::sync::mpsc::{self, Receiver, RecvError, Sender};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;

type Task = Box<dyn FnOnce() + Send>;

/// Threads that run queued jobs in the order they were queued.
///
/// The first [`WorkerPool::spawn`] starts them: one fewer than the machine's
/// cores, at least one and at most the pool's `max_workers`. When no thread
/// can start, as on a target without threads, `spawn` returns `None` and the
/// caller runs the job itself. Dropping the pool lets its threads finish the
/// jobs already queued, then end.
pub struct WorkerPool {
    name: &'static str,
    max_workers: usize,
    workers: OnceLock<Workers>,
}

struct Workers {
    /// `None` when no thread started.
    tasks: Option<Sender<Task>>,
    count: usize,
}

impl WorkerPool {
    /// A pool of at most `max_workers` threads, named `{name}-{index}`.
    pub const fn new(name: &'static str, max_workers: usize) -> Self {
        Self {
            name,
            max_workers,
            workers: OnceLock::new(),
        }
    }

    /// Queue `job` on a worker thread. `None` when no worker thread could
    /// start: the caller then runs `job` itself.
    pub fn spawn<T, F>(&self, job: F) -> Option<JobHandle<T>>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let workers = self.workers.get_or_init(|| Workers::start(self.name, self.max_workers));
        let tasks = workers.tasks.as_ref()?;
        let state = Arc::new(JobState {
            cancelled: AtomicBool::new(false),
            answer: Mutex::new(Answer::Pending),
            answered: Condvar::new(),
        });
        let task_state = Arc::clone(&state);
        tasks.send(Box::new(move || task_state.run(job))).ok()?;
        Some(JobHandle { state })
    }

    /// How many worker threads started; 0 before the first job.
    pub fn worker_count(&self) -> usize {
        self.workers.get().map_or(0, |workers| workers.count)
    }
}

impl fmt::Debug for WorkerPool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkerPool")
            .field("name", &self.name)
            .field("max_workers", &self.max_workers)
            .finish_non_exhaustive()
    }
}

impl Workers {
    fn start(name: &'static str, max_workers: usize) -> Self {
        let wanted = thread::available_parallelism()
            .map_or(1, NonZeroUsize::get)
            .saturating_sub(1)
            .clamp(1, max_workers.max(1));
        let (tasks, queue) = mpsc::channel::<Task>();
        let queue = Arc::new(Mutex::new(queue));
        let count = (0..wanted)
            .filter(|index| {
                let queue = Arc::clone(&queue);
                thread::Builder::new()
                    .name(format!("{name}-{index}"))
                    .spawn(move || work(&queue))
                    .is_ok()
            })
            .count();
        Self {
            tasks: (count > 0).then_some(tasks),
            count,
        }
    }
}

/// Run queued tasks until the queue closes.
fn work(queue: &Mutex<Receiver<Task>>) {
    while let Ok(task) = next_task(queue) {
        task();
    }
}

/// The lock is held while waiting for a task, never while running one.
fn next_task(queue: &Mutex<Receiver<Task>>) -> Result<Task, RecvError> {
    lock(queue).recv()
}

/// A job queued on a [`WorkerPool`]. Dropping it before the job starts keeps
/// the job from running.
#[must_use = "dropping a job handle cancels the job"]
pub struct JobHandle<T> {
    state: Arc<JobState<T>>,
}

impl<T> JobHandle<T> {
    /// Whether the job has run, so [`JobHandle::wait`] returns at once.
    pub fn is_finished(&self) -> bool {
        !matches!(*lock(&self.state.answer), Answer::Pending)
    }

    /// Block until the job has run, then take its answer.
    pub fn wait(self) -> Result<T, JobPanicked> {
        let mut answer = lock(&self.state.answer);
        loop {
            match mem::replace(&mut *answer, Answer::Pending) {
                Answer::Done(value) => return Ok(value),
                Answer::Panicked => return Err(JobPanicked),
                Answer::Pending => {
                    answer = self.state.answered.wait(answer).unwrap_or_else(PoisonError::into_inner);
                }
            }
        }
    }
}

impl<T> Drop for JobHandle<T> {
    fn drop(&mut self) {
        self.state.cancelled.store(true, Ordering::Relaxed);
    }
}

impl<T> fmt::Debug for JobHandle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JobHandle")
            .field("finished", &self.is_finished())
            .finish()
    }
}

/// A job panicked before it gave an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the job panicked before it gave an answer")]
pub struct JobPanicked;

struct JobState<T> {
    cancelled: AtomicBool,
    answer: Mutex<Answer<T>>,
    answered: Condvar,
}

enum Answer<T> {
    Pending,
    Done(T),
    Panicked,
}

impl<T> JobState<T> {
    /// Run `job` unless its handle is gone. A panic is caught, so the
    /// worker goes on to the next job.
    fn run(&self, job: impl FnOnce() -> T) {
        if self.cancelled.load(Ordering::Relaxed) {
            return;
        }
        let answer = match catch_unwind(AssertUnwindSafe(job)) {
            Ok(value) => Answer::Done(value),
            Err(_) => Answer::Panicked,
        };
        *lock(&self.answer) = answer;
        self.answered.notify_all();
    }
}

/// No code panics while it holds one of these locks, so a poisoned lock
/// still holds a whole value.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "tests/worker_pool.rs"]
mod tests;

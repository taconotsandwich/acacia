use acacia_core::__private::sync::Mutex;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};
#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
use {
    alloc::boxed::Box,
    core::any::Any,
    core::panic::AssertUnwindSafe,
    core::sync::atomic::AtomicBool,
    smallvec::SmallVec,
    std::panic::{catch_unwind, resume_unwind},
    std::sync::{Condvar, Mutex as StdMutex, PoisonError},
};

/// Execution lane assigned to a ready job when parallel scheduling is enabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadyRoute {
    /// Eligible to run on a worker thread, or on the calling thread when
    /// running sequentially or as a lone frontier.
    Worker,
    /// Must execute on the calling thread.
    Caller,
}

/// Retained dependency scheduler for DAG-ordered jobs.
///
/// Slots are reset in place between runs so repeated executions on a stable
/// graph reuse the underlying job, result, dependency-count, and frontier buffers.
pub struct ReadyExecutor<J, O> {
    jobs: Vec<Mutex<Option<J>>>,
    results: Vec<Mutex<Option<O>>>,
    remaining: Vec<AtomicU32>,
    ready: Vec<usize>,
}

impl<J, O> Default for ReadyExecutor<J, O> {
    fn default() -> Self {
        Self {
            jobs: Vec::new(),
            results: Vec::new(),
            remaining: Vec::new(),
            ready: Vec::new(),
        }
    }
}

impl<J, O> ReadyExecutor<J, O> {
    /// Populate job slots and initial dependency counts, reusing existing storage.
    pub fn prepare(&mut self, jobs: impl ExactSizeIterator<Item = J>, initial_dependencies: &[u32]) {
        let count = jobs.len();
        assert_eq!(count, initial_dependencies.len());

        self.jobs.truncate(count);
        self.results.truncate(count);
        self.remaining.truncate(count);
        while self.jobs.len() < count {
            self.jobs.push(Mutex::new(None));
            self.results.push(Mutex::new(None));
            self.remaining.push(AtomicU32::new(0));
        }

        for (index, job) in jobs.enumerate() {
            let job_slot = self.jobs[index].get_mut();
            assert!(job_slot.is_none(), "previous job was not consumed");
            *job_slot = Some(job);

            let result_slot = self.results[index].get_mut();
            assert!(result_slot.is_none(), "previous result was not consumed");
            self.remaining[index].store(initial_dependencies[index], Ordering::Relaxed);
        }
        // Room for every job, so a run that follows a run of the other kind
        // finds its frontier buffer allocated.
        self.ready.clear();
        self.ready.reserve(count);
    }

    /// Execute all reachable jobs in dependency order and store outputs by job index.
    pub fn execute<R, F>(&mut self, dependents: &[Vec<usize>], maximum_frontier_width: usize, route: R, execute: F)
    where
        J: Send,
        O: Send,
        R: Fn(usize) -> ReadyRoute + Sync,
        F: Fn(J, ReadyRoute) -> O + Sync,
    {
        assert_eq!(self.jobs.len(), dependents.len());
        if self.jobs.is_empty() {
            return;
        }

        self.dispatch(dependents, maximum_frontier_width, route, execute);
    }

    /// Consume outputs in job index order.
    pub fn take_results(&mut self) -> impl Iterator<Item = O> + '_ {
        self.results.iter_mut().enumerate().map(|(index, slot)| {
            slot.get_mut()
                .take()
                .unwrap_or_else(|| panic!("job {index} was never scheduled"))
        })
    }

    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    fn dispatch<R, F>(&mut self, dependents: &[Vec<usize>], maximum_frontier_width: usize, route: R, execute: F)
    where
        J: Send,
        O: Send,
        R: Fn(usize) -> ReadyRoute + Sync,
        F: Fn(J, ReadyRoute) -> O + Sync,
    {
        let nested_single_worker = rayon::current_thread_index().is_some() && rayon::current_num_threads() == 1;
        if maximum_frontier_width > 1 && !nested_single_worker {
            self.execute_parallel(dependents, &route, &execute);
            return;
        }
        self.execute_sequential(dependents, execute);
    }

    #[cfg(not(all(feature = "parallel", not(target_arch = "wasm32"))))]
    fn dispatch<R, F>(&mut self, dependents: &[Vec<usize>], maximum_frontier_width: usize, route: R, execute: F)
    where
        J: Send,
        O: Send,
        R: Fn(usize) -> ReadyRoute + Sync,
        F: Fn(J, ReadyRoute) -> O + Sync,
    {
        let _ = (maximum_frontier_width, route);
        self.execute_sequential(dependents, execute);
    }

    fn execute_sequential<F>(&mut self, dependents: &[Vec<usize>], execute: F)
    where
        F: Fn(J, ReadyRoute) -> O,
    {
        let Self {
            jobs,
            results,
            remaining,
            ready,
        } = self;
        ready.extend(
            remaining
                .iter()
                .enumerate()
                .filter_map(|(index, count)| (count.load(Ordering::Relaxed) == 0).then_some(index)),
        );

        while let Some(index) = ready.pop() {
            let job = jobs[index]
                .get_mut()
                .take()
                .unwrap_or_else(|| panic!("job {index} was scheduled twice"));
            *results[index].get_mut() = Some(execute(job, ReadyRoute::Caller));

            for &dependent in &dependents[index] {
                let previous = remaining[dependent].load(Ordering::Relaxed);
                assert!(previous > 0, "dependency completed more than once");
                remaining[dependent].store(previous - 1, Ordering::Relaxed);
                if previous == 1 {
                    ready.push(dependent);
                }
            }
        }
    }

    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    fn execute_parallel<R, F>(&mut self, dependents: &[Vec<usize>], route: &R, execute: &F)
    where
        J: Send,
        O: Send,
        R: Fn(usize) -> ReadyRoute + Sync,
        F: Fn(J, ReadyRoute) -> O + Sync,
    {
        let Self {
            jobs,
            results,
            remaining,
            ready,
        } = self;
        ready.clear();
        let mut initial_workers = Vec::new();
        for (index, count) in remaining.iter().enumerate() {
            if count.load(Ordering::Relaxed) == 0 {
                match route(index) {
                    ReadyRoute::Caller => ready.push(index),
                    ReadyRoute::Worker => initial_workers.push(index),
                }
            }
        }
        if ready.is_empty() && initial_workers.is_empty() {
            return;
        }

        let state = ParallelState {
            jobs,
            results,
            remaining,
            dependents,
            route,
            execute,
            aborted: AtomicBool::new(false),
            queue: StdMutex::new(ParallelQueue {
                caller_ready: core::mem::take(ready),
                completed: Vec::new(),
                active_workers: 0,
                caller_running: false,
                panic: None,
            }),
            wake: Condvar::new(),
        };

        let panic_payload = rayon::in_place_scope(|scope| {
            let _guard = CallerGuard {
                state: &state,
                ready_slot: ready,
            };
            drive_caller_loop(scope, &state, initial_workers)
        });

        if let Some(payload) = panic_payload {
            resume_unwind(payload);
        }
    }

    #[cfg(test)]
    pub(crate) fn allocation_ptrs(&self) -> (*const (), *const (), *const (), *const usize) {
        (
            self.jobs.as_ptr().cast(),
            self.results.as_ptr().cast(),
            self.remaining.as_ptr().cast(),
            self.ready.as_ptr(),
        )
    }
}

/// Maximum number of concurrently ready nodes across any topological frontier
/// of the dependency graph.
pub fn maximum_frontier_width(initial_dependencies: &[u32], dependents: &[Vec<usize>]) -> usize {
    assert_eq!(initial_dependencies.len(), dependents.len());
    let mut remaining = initial_dependencies.to_vec();
    let mut frontier: Vec<usize> = remaining
        .iter()
        .enumerate()
        .filter_map(|(index, count)| (*count == 0).then_some(index))
        .collect();
    let mut next = Vec::with_capacity(frontier.len());
    let mut maximum = frontier.len();

    while !frontier.is_empty() {
        next.clear();
        for index in frontier.drain(..) {
            for &dependent in &dependents[index] {
                remaining[dependent] -= 1;
                if remaining[dependent] == 0 {
                    next.push(dependent);
                }
            }
        }
        core::mem::swap(&mut frontier, &mut next);
        maximum = maximum.max(frontier.len());
    }

    maximum
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
struct ParallelQueue {
    caller_ready: Vec<usize>,
    completed: Vec<usize>,
    active_workers: usize,
    caller_running: bool,
    panic: Option<Box<dyn Any + Send>>,
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
struct ParallelState<'data, J, O, R, F> {
    jobs: &'data [Mutex<Option<J>>],
    results: &'data [Mutex<Option<O>>],
    remaining: &'data [AtomicU32],
    dependents: &'data [Vec<usize>],
    route: &'data R,
    execute: &'data F,
    aborted: AtomicBool,
    queue: StdMutex<ParallelQueue>,
    wake: Condvar,
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
struct CallerGuard<'data, 'ready, J, O, R, F> {
    state: &'data ParallelState<'data, J, O, R, F>,
    ready_slot: &'ready mut Vec<usize>,
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
impl<J, O, R, F> Drop for CallerGuard<'_, '_, J, O, R, F> {
    fn drop(&mut self) {
        self.state.aborted.store(true, Ordering::Release);
        let mut queue = self.state.queue.lock().unwrap_or_else(PoisonError::into_inner);
        queue.caller_running = false;
        *self.ready_slot = core::mem::take(&mut queue.caller_ready);
        self.ready_slot.clear();
    }
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
struct WorkerGuard<'data, J, O, R, F> {
    state: &'data ParallelState<'data, J, O, R, F>,
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
impl<J, O, R, F> Drop for WorkerGuard<'_, J, O, R, F> {
    fn drop(&mut self) {
        let mut queue = self.state.queue.lock().unwrap_or_else(PoisonError::into_inner);
        queue.active_workers -= 1;
        if queue.active_workers == 0 {
            self.state.wake.notify_all();
        }
    }
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
enum CallerAction {
    ProcessCompleted,
    RunLocal(usize),
    Panic(Box<dyn Any + Send>),
    Done,
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
fn drive_caller_loop<'scope, 'data: 'scope, J, O, R, F>(
    scope: &rayon::Scope<'scope>,
    state: &'scope ParallelState<'data, J, O, R, F>,
    mut pending_workers: Vec<usize>,
) -> Option<Box<dyn Any + Send>>
where
    J: Send + 'scope,
    O: Send + 'scope,
    R: Fn(usize) -> ReadyRoute + Sync + 'data,
    F: Fn(J, ReadyRoute) -> O + Sync + 'data,
{
    let mut completed_batch = SmallVec::<[usize; 8]>::new();

    loop {
        completed_batch.clear();
        let action = {
            let mut queue = state.queue.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if let Some(payload) = queue.panic.take() {
                    break CallerAction::Panic(payload);
                }
                if !queue.completed.is_empty() {
                    completed_batch.extend(queue.completed.drain(..));
                    break CallerAction::ProcessCompleted;
                }
                if !pending_workers.is_empty() {
                    if queue.caller_ready.is_empty() && queue.active_workers == 0 && pending_workers.len() == 1 {
                        let index = pending_workers.pop().expect("pending_workers has length 1");
                        queue.caller_running = true;
                        break CallerAction::RunLocal(index);
                    }
                    queue.active_workers += pending_workers.len();
                    for worker_index in pending_workers.drain(..) {
                        spawn_worker_chain(scope, worker_index, state);
                    }
                    continue;
                }
                if let Some(index) = queue.caller_ready.pop() {
                    queue.caller_running = true;
                    break CallerAction::RunLocal(index);
                }
                if queue.active_workers == 0 {
                    break CallerAction::Done;
                }
                // A caller running inside a Rayon pool occupies one worker slot, so
                // assist queued pool tasks while waiting to prevent pool starvation.
                if rayon::current_thread_index().is_some() {
                    drop(queue);
                    if matches!(rayon::yield_now(), Some(rayon::Yield::Idle)) {
                        std::thread::yield_now();
                    }
                    queue = state.queue.lock().unwrap_or_else(PoisonError::into_inner);
                } else {
                    queue = state.wake.wait(queue).unwrap_or_else(PoisonError::into_inner);
                }
            }
        };

        match action {
            CallerAction::Panic(payload) => return Some(payload),
            CallerAction::Done => return None,
            CallerAction::ProcessCompleted => {
                let mut new_caller = SmallVec::<[usize; 4]>::new();
                for completed_index in completed_batch.drain(..) {
                    let (caller_deps, worker_deps) = release_dependents(completed_index, state);
                    new_caller.extend(caller_deps);
                    pending_workers.extend(worker_deps);
                }
                if !new_caller.is_empty() {
                    let mut queue = state.queue.lock().unwrap_or_else(PoisonError::into_inner);
                    queue.caller_ready.extend(new_caller);
                }
            }
            CallerAction::RunLocal(index) => {
                let job = state.jobs[index]
                    .lock()
                    .take()
                    .unwrap_or_else(|| panic!("job {index} was scheduled twice"));
                let output = (state.execute)(job, ReadyRoute::Caller);
                *state.results[index].lock() = Some(output);

                let (new_caller, new_worker) = release_dependents(index, state);
                pending_workers.extend(new_worker);
                let mut queue = state.queue.lock().unwrap_or_else(PoisonError::into_inner);
                queue.caller_running = false;
                queue.caller_ready.extend(new_caller);
            }
        }
    }
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
fn release_dependents<J, O, R, F>(
    index: usize,
    state: &ParallelState<'_, J, O, R, F>,
) -> (SmallVec<[usize; 4]>, SmallVec<[usize; 4]>)
where
    R: Fn(usize) -> ReadyRoute + Sync,
{
    let mut new_caller = SmallVec::new();
    let mut new_worker = SmallVec::new();
    for &dependent in &state.dependents[index] {
        let previous = state.remaining[dependent].fetch_sub(1, Ordering::AcqRel);
        assert!(previous > 0, "dependency completed more than once");
        if previous == 1 {
            match (state.route)(dependent) {
                ReadyRoute::Caller => new_caller.push(dependent),
                ReadyRoute::Worker => new_worker.push(dependent),
            }
        }
    }
    (new_caller, new_worker)
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
fn spawn_worker_chain<'scope, 'data: 'scope, J, O, R, F>(
    scope: &rayon::Scope<'scope>,
    index: usize,
    state: &'scope ParallelState<'data, J, O, R, F>,
) where
    J: Send + 'scope,
    O: Send + 'scope,
    R: Fn(usize) -> ReadyRoute + Sync + 'data,
    F: Fn(J, ReadyRoute) -> O + Sync + 'data,
{
    scope.spawn(move |scope| run_worker_chain(scope, index, state));
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
fn run_worker_chain<'scope, 'data: 'scope, J, O, R, F>(
    scope: &rayon::Scope<'scope>,
    mut index: usize,
    state: &'scope ParallelState<'data, J, O, R, F>,
) where
    J: Send + 'scope,
    O: Send + 'scope,
    R: Fn(usize) -> ReadyRoute + Sync + 'data,
    F: Fn(J, ReadyRoute) -> O + Sync + 'data,
{
    let _guard = WorkerGuard { state };

    loop {
        if state.aborted.load(Ordering::Acquire) {
            return;
        }

        let step = catch_unwind(AssertUnwindSafe(|| {
            let job = state.jobs[index]
                .lock()
                .take()
                .unwrap_or_else(|| panic!("job {index} was scheduled twice"));
            let output = (state.execute)(job, ReadyRoute::Worker);
            *state.results[index].lock() = Some(output);
        }));

        if let Err(payload) = step {
            record_worker_panic(state, payload);
            return;
        }

        // When the calling thread is idle, retire and hand completions back under one lock
        // so the caller sees the updated active_workers count and runs lone frontiers locally.
        {
            let mut queue = state.queue.lock().unwrap_or_else(PoisonError::into_inner);
            if !queue.caller_running {
                core::mem::forget(_guard);
                queue.active_workers -= 1;
                queue.completed.push(index);
                state.wake.notify_all();
                return;
            }
        }

        let release = catch_unwind(AssertUnwindSafe(|| release_dependents(index, state)));
        let (new_caller, new_worker) = match release {
            Ok(ready) => ready,
            Err(payload) => {
                record_worker_panic(state, payload);
                return;
            }
        };

        let mut queue = state.queue.lock().unwrap_or_else(PoisonError::into_inner);
        if !new_caller.is_empty() {
            queue.caller_ready.extend(new_caller);
            state.wake.notify_all();
        }

        match new_worker.as_slice() {
            [] => {
                core::mem::forget(_guard);
                queue.active_workers -= 1;
                if queue.active_workers == 0 {
                    state.wake.notify_all();
                }
                return;
            }
            &[next] => index = next,
            &[first, ref rest @ ..] => {
                queue.active_workers += rest.len();
                drop(queue);
                for &extra in rest {
                    spawn_worker_chain(scope, extra, state);
                }
                index = first;
            }
        }
    }
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
fn record_worker_panic<J, O, R, F>(state: &ParallelState<'_, J, O, R, F>, payload: Box<dyn Any + Send>) {
    state.aborted.store(true, Ordering::Release);
    let mut queue = state.queue.lock().unwrap_or_else(PoisonError::into_inner);
    queue.panic.get_or_insert(payload);
    state.wake.notify_all();
}

use std::sync::{
    Mutex,
    atomic::{AtomicU32, Ordering},
};

/// Retained dependency scheduler for render-recording jobs.
///
/// Slots are reset in place between frames so an unchanged render graph does
/// not allocate one mutex and atomic dependency counter per pass every frame.
pub(crate) struct ReadyExecutor<J, O> {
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
    pub(crate) fn prepare(
        &mut self,
        jobs: impl ExactSizeIterator<Item = J>,
        initial_dependencies: &[u32],
    ) {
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
            let job_slot = self.jobs[index]
                .get_mut()
                .expect("render recording job lock must not be poisoned");
            assert!(job_slot.is_none(), "previous render job was not consumed");
            *job_slot = Some(job);

            let result_slot = self.results[index]
                .get_mut()
                .expect("render recording result lock must not be poisoned");
            assert!(
                result_slot.is_none(),
                "previous render result was not consumed"
            );
            self.remaining[index].store(initial_dependencies[index], Ordering::Relaxed);
        }
        self.ready.clear();
    }

    pub(crate) fn execute<F>(
        &mut self,
        dependents: &[Vec<usize>],
        maximum_frontier_width: usize,
        execute: F,
    ) where
        J: Send,
        O: Send,
        F: Fn(J) -> O + Sync,
    {
        assert_eq!(self.jobs.len(), dependents.len());
        if self.jobs.is_empty() {
            return;
        }

        #[cfg(feature = "parallel")]
        {
            let nested_single_worker =
                rayon::current_thread_index().is_some() && rayon::current_num_threads() == 1;
            if maximum_frontier_width > 1 && !nested_single_worker {
                self.execute_parallel(dependents, &execute);
                return;
            }
        }

        #[cfg(not(feature = "parallel"))]
        let _ = maximum_frontier_width;
        self.execute_sequential(dependents, execute);
    }

    pub(crate) fn take_results(&mut self) -> impl Iterator<Item = O> + '_ {
        self.results.iter_mut().enumerate().map(|(index, slot)| {
            slot.get_mut()
                .expect("render recording result lock must not be poisoned")
                .take()
                .unwrap_or_else(|| panic!("render recording job {index} was never scheduled"))
        })
    }

    fn execute_sequential<F>(&mut self, dependents: &[Vec<usize>], execute: F)
    where
        F: Fn(J) -> O,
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
                .expect("render recording job lock must not be poisoned")
                .take()
                .unwrap_or_else(|| panic!("render recording job {index} was scheduled twice"));
            *results[index]
                .get_mut()
                .expect("render recording result lock must not be poisoned") = Some(execute(job));

            for &dependent in &dependents[index] {
                let previous = remaining[dependent].load(Ordering::Relaxed);
                assert!(previous > 0, "render dependency completed more than once");
                remaining[dependent].store(previous - 1, Ordering::Relaxed);
                if previous == 1 {
                    ready.push(dependent);
                }
            }
        }
    }

    #[cfg(feature = "parallel")]
    fn execute_parallel<F>(&mut self, dependents: &[Vec<usize>], execute: &F)
    where
        J: Send,
        O: Send,
        F: Fn(J) -> O + Sync,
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
        let local_root = ready.pop();
        let state = ExecutionState {
            jobs,
            results,
            remaining,
            dependents,
            execute,
        };

        rayon::in_place_scope(|scope| {
            for index in ready.drain(..) {
                spawn_ready(scope, index, &state);
            }
            if let Some(index) = local_root {
                run_ready_chain(scope, index, &state);
            }
        });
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

#[cfg(feature = "parallel")]
struct ExecutionState<'data, J, O, F> {
    jobs: &'data [Mutex<Option<J>>],
    results: &'data [Mutex<Option<O>>],
    remaining: &'data [AtomicU32],
    dependents: &'data [Vec<usize>],
    execute: &'data F,
}

#[cfg(feature = "parallel")]
fn spawn_ready<'scope, 'data: 'scope, J, O, F>(
    scope: &rayon::Scope<'scope>,
    index: usize,
    state: &'scope ExecutionState<'data, J, O, F>,
) where
    J: Send + 'scope,
    O: Send + 'scope,
    F: Fn(J) -> O + Sync + 'data,
{
    scope.spawn(move |scope| run_ready_chain(scope, index, state));
}

#[cfg(feature = "parallel")]
fn run_ready_chain<'scope, 'data: 'scope, J, O, F>(
    scope: &rayon::Scope<'scope>,
    mut index: usize,
    state: &'scope ExecutionState<'data, J, O, F>,
) where
    J: Send + 'scope,
    O: Send + 'scope,
    F: Fn(J) -> O + Sync + 'data,
{
    loop {
        let job = state.jobs[index]
            .lock()
            .expect("render recording job lock must not be poisoned")
            .take()
            .unwrap_or_else(|| panic!("render recording job {index} was scheduled twice"));
        let output = (state.execute)(job);
        *state.results[index]
            .lock()
            .expect("render recording result lock must not be poisoned") = Some(output);

        let mut inline_dependent = None;
        for &dependent in &state.dependents[index] {
            let previous = state.remaining[dependent].fetch_sub(1, Ordering::AcqRel);
            assert!(previous > 0, "render dependency completed more than once");
            if previous == 1 {
                if inline_dependent.is_none() {
                    inline_dependent = Some(dependent);
                } else {
                    spawn_ready(scope, dependent, state);
                }
            }
        }

        let Some(dependent) = inline_dependent else {
            return;
        };
        index = dependent;
    }
}

#[cfg(test)]
#[path = "../tests/execute/schedule/mod.rs"]
mod tests;

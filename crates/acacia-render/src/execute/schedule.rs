#[cfg(feature = "parallel")]
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Mutex,
};

/// Run every job exactly once in dependency order and return the outputs
/// indexed by job, recording independent passes on `rayon`'s pool.
#[cfg(feature = "parallel")]
pub(super) fn execute_ready<J, O, F>(
    jobs: Vec<J>,
    initial_dependencies: &[u32],
    dependents: &[Vec<usize>],
    execute: F,
) -> Vec<O>
where
    J: Send,
    O: Send,
    F: Fn(J) -> O + Sync,
{
    assert_eq!(jobs.len(), initial_dependencies.len());
    assert_eq!(jobs.len(), dependents.len());
    if jobs.is_empty() {
        return Vec::new();
    }

    let state = ExecutionState {
        jobs: jobs.into_iter().map(|job| Mutex::new(Some(job))).collect(),
        results: (0..initial_dependencies.len())
            .map(|_| Mutex::new(None))
            .collect(),
        remaining: initial_dependencies
            .iter()
            .copied()
            .map(AtomicU32::new)
            .collect(),
        dependents,
        execute: &execute,
    };

    rayon::scope(|scope| {
        for (index, dependencies) in initial_dependencies.iter().copied().enumerate() {
            if dependencies == 0 {
                spawn_ready(scope, index, &state);
            }
        }
    });

    state
        .results
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            result
                .into_inner()
                .expect("render recording result lock must not be poisoned")
                .unwrap_or_else(|| panic!("render recording job {index} was never scheduled"))
        })
        .collect()
}

/// Sequential counterpart selected when the `parallel` feature is off: take a
/// job whose prerequisites are all done, run it on the calling thread, and
/// release whatever it unblocks.
///
/// The `Send`/`Sync` bounds are the threaded implementation's and are kept so
/// flipping the feature never changes this function's signature. Results stay
/// indexed by job, so the caller submits command buffers in the same order
/// either way -- only the recording overlap differs.
#[cfg(not(feature = "parallel"))]
pub(super) fn execute_ready<J, O, F>(
    jobs: Vec<J>,
    initial_dependencies: &[u32],
    dependents: &[Vec<usize>],
    execute: F,
) -> Vec<O>
where
    J: Send,
    O: Send,
    F: Fn(J) -> O + Sync,
{
    let count = jobs.len();
    assert_eq!(count, initial_dependencies.len());
    assert_eq!(count, dependents.len());

    let mut jobs: Vec<Option<J>> = jobs.into_iter().map(Some).collect();
    let mut results: Vec<Option<O>> = (0..count).map(|_| None).collect();
    let mut remaining = initial_dependencies.to_vec();
    let mut ready: Vec<usize> = (0..count).filter(|&index| remaining[index] == 0).collect();

    while let Some(index) = ready.pop() {
        let job = jobs[index]
            .take()
            .unwrap_or_else(|| panic!("render recording job {index} was scheduled twice"));
        results[index] = Some(execute(job));

        for &dependent in &dependents[index] {
            let previous = remaining[dependent];
            assert!(previous > 0, "render dependency completed more than once");
            remaining[dependent] = previous - 1;
            if previous == 1 {
                ready.push(dependent);
            }
        }
    }

    results
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            result.unwrap_or_else(|| panic!("render recording job {index} was never scheduled"))
        })
        .collect()
}

#[cfg(feature = "parallel")]
struct ExecutionState<'data, J, O, F> {
    jobs: Vec<Mutex<Option<J>>>,
    results: Vec<Mutex<Option<O>>>,
    remaining: Vec<AtomicU32>,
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
    scope.spawn(move |scope| {
        let job = state.jobs[index]
            .lock()
            .expect("render recording job lock must not be poisoned")
            .take()
            .unwrap_or_else(|| panic!("render recording job {index} was scheduled twice"));
        let output = (state.execute)(job);
        *state.results[index]
            .lock()
            .expect("render recording result lock must not be poisoned") = Some(output);

        for &dependent in &state.dependents[index] {
            let previous = state.remaining[dependent].fetch_sub(1, Ordering::AcqRel);
            assert!(previous > 0, "render dependency completed more than once");
            if previous == 1 {
                spawn_ready(scope, dependent, state);
            }
        }
    });
}

#[cfg(test)]
#[path = "../tests/execute/schedule/mod.rs"]
mod tests;

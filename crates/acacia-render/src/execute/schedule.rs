use std::sync::{
    atomic::{AtomicU32, Ordering},
    Mutex,
};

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

struct ExecutionState<'data, J, O, F> {
    jobs: Vec<Mutex<Option<J>>>,
    results: Vec<Mutex<Option<O>>>,
    remaining: Vec<AtomicU32>,
    dependents: &'data [Vec<usize>],
    execute: &'data F,
}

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
mod tests {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Barrier, Mutex,
    };
    use std::time::Duration;

    use super::execute_ready;

    #[test]
    fn independent_jobs_actually_overlap() {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap();
        let barrier = Arc::new(Barrier::new(2));
        let outputs = pool.install(|| {
            execute_ready(vec![0, 1], &[0, 0], &[vec![], vec![]], |job| {
                barrier.wait();
                job
            })
        });

        assert_eq!(outputs, vec![0, 1]);
    }

    #[test]
    fn dependent_starts_after_its_prerequisite() {
        let prerequisite_finished = AtomicBool::new(false);
        let outputs = execute_ready(vec![0, 1], &[0, 1], &[vec![1], vec![]], |job| {
            if job == 0 {
                prerequisite_finished.store(true, Ordering::Release);
            } else {
                assert!(prerequisite_finished.load(Ordering::Acquire));
            }
            job
        });

        assert_eq!(outputs, vec![0, 1]);
    }

    #[test]
    fn newly_ready_job_does_not_wait_for_an_unrelated_root() {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap();
        let (release, wait) = mpsc::channel();
        let wait = Mutex::new(wait);
        let outputs = pool.install(|| {
            execute_ready(
                vec![0, 1, 2],
                &[0, 0, 1],
                &[vec![], vec![2], vec![]],
                |job| match job {
                    0 => wait
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(1))
                        .is_ok(),
                    1 => true,
                    2 => release.send(()).is_ok(),
                    _ => unreachable!(),
                },
            )
        });

        assert_eq!(outputs, vec![true, true, true]);
    }

    #[test]
    fn completion_order_does_not_change_result_order() {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap();
        let barrier = Arc::new(Barrier::new(2));
        let second_finished = AtomicBool::new(false);
        let completion = Mutex::new(Vec::new());
        let outputs = pool.install(|| {
            execute_ready(vec![0, 1], &[0, 0], &[vec![], vec![]], |job| {
                barrier.wait();
                if job == 0 {
                    while !second_finished.load(Ordering::Acquire) {
                        std::thread::yield_now();
                    }
                } else {
                    completion.lock().unwrap().push(1);
                    second_finished.store(true, Ordering::Release);
                }
                if job == 0 {
                    completion.lock().unwrap().push(0);
                }
                job
            })
        });

        assert_eq!(completion.into_inner().unwrap(), vec![1, 0]);
        assert_eq!(outputs, vec![0, 1]);
    }
}

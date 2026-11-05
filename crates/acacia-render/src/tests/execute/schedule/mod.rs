use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(feature = "parallel")]
use std::sync::{Arc, Barrier, Mutex, mpsc};
#[cfg(feature = "parallel")]
use std::time::Duration;

use super::ReadyExecutor;

fn execute_ready<J, O, F>(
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
    let maximum_frontier_width = jobs.len();
    let mut executor = ReadyExecutor::default();
    executor.prepare(jobs.into_iter(), initial_dependencies);
    executor.execute(dependents, maximum_frontier_width, execute);
    executor.take_results().collect()
}

#[test]
fn consecutive_runs_reuse_scheduler_allocations() {
    let mut executor = ReadyExecutor::default();
    let dependencies = [0, 0];
    let dependents = [vec![], vec![]];

    executor.prepare(vec![0, 1].into_iter(), &dependencies);
    executor.execute(&dependents, 2, |job| job);
    assert_eq!(executor.take_results().collect::<Vec<_>>(), vec![0, 1]);
    let first_allocations = executor.allocation_ptrs();

    executor.prepare(vec![2, 3].into_iter(), &dependencies);
    executor.execute(&dependents, 2, |job| job);
    assert_eq!(executor.take_results().collect::<Vec<_>>(), vec![2, 3]);
    let second_allocations = executor.allocation_ptrs();

    assert_eq!(first_allocations, second_allocations);
}

#[cfg(feature = "parallel")]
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

/// A diamond is the smallest shape where a job has two prerequisites, so it
/// catches a scheduler that releases a job on the first one instead of the
/// last. Runs in both configurations: it blocks on nothing, so the sequential
/// walk is held to the same ordering contract as the threaded one.
#[test]
fn every_job_runs_after_all_of_its_prerequisites() {
    let finished = [
        AtomicBool::new(false),
        AtomicBool::new(false),
        AtomicBool::new(false),
        AtomicBool::new(false),
    ];
    let outputs = execute_ready(
        vec![0usize, 1, 2, 3],
        &[0, 1, 1, 2],
        &[vec![1, 2], vec![3], vec![3], vec![]],
        |job| {
            let prerequisites: &[usize] = match job {
                0 => &[],
                1 | 2 => &[0],
                3 => &[1, 2],
                _ => unreachable!("job {job} is not part of the diamond"),
            };
            for &prerequisite in prerequisites {
                assert!(
                    finished[prerequisite].load(Ordering::Acquire),
                    "job {job} ran before prerequisite {prerequisite}"
                );
            }
            finished[job].store(true, Ordering::Release);
            job
        },
    );

    assert_eq!(outputs, vec![0, 1, 2, 3]);
}

#[cfg(feature = "parallel")]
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

#[cfg(feature = "parallel")]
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

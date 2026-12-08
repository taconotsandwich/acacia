use alloc::format;
#[cfg(feature = "parallel")]
use alloc::string::ToString;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::panic::AssertUnwindSafe;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[cfg(feature = "parallel")]
use core::time::Duration;
#[cfg(feature = "parallel")]
use std::sync::{Mutex, mpsc};

use super::{ReadyExecutor, ReadyRoute, maximum_frontier_width};

mod routing;

fn execute_ready<J, O, R, F>(
    jobs: Vec<J>,
    initial_dependencies: &[u32],
    dependents: &[Vec<usize>],
    route: R,
    execute: F,
) -> Vec<O>
where
    J: Send,
    O: Send,
    R: Fn(usize) -> ReadyRoute + Sync,
    F: Fn(J, ReadyRoute) -> O + Sync,
{
    let width = maximum_frontier_width(initial_dependencies, dependents);
    let mut executor = ReadyExecutor::default();
    executor.prepare(jobs.into_iter(), initial_dependencies);
    executor.execute(dependents, width, route, execute);
    executor.take_results().collect()
}

#[test]
fn consecutive_runs_reuse_scheduler_allocations() {
    let mut executor = ReadyExecutor::default();
    let dependencies = [0, 0];
    let dependents = [vec![], vec![]];

    executor.prepare(vec![0, 1].into_iter(), &dependencies);
    executor.execute(&dependents, 2, |_| ReadyRoute::Worker, |job, _| job);
    assert_eq!(executor.take_results().collect::<Vec<_>>(), vec![0, 1]);
    let first_worker_allocations = executor.allocation_ptrs();

    executor.prepare(vec![2, 3].into_iter(), &dependencies);
    executor.execute(&dependents, 2, |_| ReadyRoute::Worker, |job, _| job);
    assert_eq!(executor.take_results().collect::<Vec<_>>(), vec![2, 3]);
    let second_worker_allocations = executor.allocation_ptrs();
    assert_eq!(first_worker_allocations, second_worker_allocations);

    executor.prepare(vec![4, 5].into_iter(), &dependencies);
    executor.execute(&dependents, 2, |_| ReadyRoute::Caller, |job, _| job);
    assert_eq!(executor.take_results().collect::<Vec<_>>(), vec![4, 5]);
    let first_caller_allocations = executor.allocation_ptrs();

    executor.prepare(vec![6, 7].into_iter(), &dependencies);
    executor.execute(&dependents, 2, |_| ReadyRoute::Caller, |job, _| job);
    assert_eq!(executor.take_results().collect::<Vec<_>>(), vec![6, 7]);
    let second_caller_allocations = executor.allocation_ptrs();
    assert_eq!(first_caller_allocations, second_caller_allocations);
}

#[test]
fn reusing_executor_across_varying_sizes_preserves_order() {
    let mut executor = ReadyExecutor::default();

    executor.prepare(vec![10, 20, 30].into_iter(), &[0, 0, 0]);
    executor.execute(
        &[vec![], vec![], vec![]],
        3,
        |_| ReadyRoute::Worker,
        |job, _| format!("job-{job}"),
    );
    assert_eq!(
        executor.take_results().collect::<Vec<_>>(),
        vec!["job-10", "job-20", "job-30"]
    );

    executor.prepare(vec![40].into_iter(), &[0]);
    executor.execute(&[vec![]], 1, |_| ReadyRoute::Worker, |job, _| format!("job-{job}"));
    assert_eq!(executor.take_results().collect::<Vec<_>>(), vec!["job-40"]);

    executor.prepare(Vec::<i32>::new().into_iter(), &[]);
    executor.execute(&[], 0, |_| ReadyRoute::Worker, |job, _| format!("job-{job}"));
    assert!(executor.take_results().collect::<Vec<_>>().is_empty());

    executor.prepare(vec![1, 2, 3, 4].into_iter(), &[0, 1, 1, 2]);
    executor.execute(
        &[vec![1, 2], vec![3], vec![3], vec![]],
        2,
        |index| {
            if index % 2 == 0 {
                ReadyRoute::Caller
            } else {
                ReadyRoute::Worker
            }
        },
        |job, _| format!("job-{job}"),
    );
    assert_eq!(
        executor.take_results().collect::<Vec<_>>(),
        vec!["job-1", "job-2", "job-3", "job-4"]
    );
}

#[cfg(feature = "parallel")]
#[test]
fn independent_jobs_actually_overlap() {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().unwrap();
    let (a_tx, a_rx) = mpsc::sync_channel(1);
    let (b_tx, b_rx) = mpsc::sync_channel(1);
    let a_rx = Mutex::new(a_rx);
    let b_rx = Mutex::new(b_rx);
    let outputs = pool.install(|| {
        execute_ready(
            vec![0, 1],
            &[0, 0],
            &[vec![], vec![]],
            |_| ReadyRoute::Worker,
            |job, route| {
                assert_eq!(route, ReadyRoute::Worker);
                if job == 0 {
                    a_tx.send(()).unwrap();
                    b_rx.lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(1))
                        .expect("job 1 did not overlap job 0");
                } else {
                    b_tx.send(()).unwrap();
                    a_rx.lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(1))
                        .expect("job 0 did not overlap job 1");
                }
                job
            },
        )
    });

    assert_eq!(outputs, vec![0, 1]);
}

#[test]
fn dependent_starts_after_its_prerequisite() {
    let prerequisite_finished = AtomicBool::new(false);
    let outputs = execute_ready(
        vec![0, 1],
        &[0, 1],
        &[vec![1], vec![]],
        |_| ReadyRoute::Worker,
        |job, _| {
            if job == 0 {
                prerequisite_finished.store(true, Ordering::Release);
            } else {
                assert!(prerequisite_finished.load(Ordering::Acquire));
            }
            job
        },
    );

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
        |_| ReadyRoute::Worker,
        |job, _| {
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
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().unwrap();
    let (release, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let outputs = pool.install(|| {
        execute_ready(
            vec![0, 1, 2],
            &[0, 0, 1],
            &[vec![], vec![2], vec![]],
            |_| ReadyRoute::Worker,
            |job, _| match job {
                0 => wait.lock().unwrap().recv_timeout(Duration::from_secs(1)).is_ok(),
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
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().unwrap();
    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let (done_tx, done_rx) = mpsc::sync_channel(1);
    let started_rx = Mutex::new(started_rx);
    let done_rx = Mutex::new(done_rx);
    let completion = Mutex::new(Vec::new());
    let outputs = pool.install(|| {
        execute_ready(
            vec![0, 1],
            &[0, 0],
            &[vec![], vec![]],
            |_| ReadyRoute::Worker,
            |job, _| {
                if job == 0 {
                    started_tx.send(()).unwrap();
                    done_rx
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(1))
                        .expect("job 1 did not finish before job 0");
                    completion.lock().unwrap().push(0);
                } else {
                    started_rx
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(1))
                        .expect("job 0 did not start");
                    completion.lock().unwrap().push(1);
                    done_tx.send(()).unwrap();
                }
                job.to_string()
            },
        )
    });

    assert_eq!(completion.into_inner().unwrap(), vec![1, 0]);
    assert_eq!(outputs, vec!["0", "1"]);
}

#[test]
fn maximum_frontier_width_handles_shapes_and_cycles() {
    assert_eq!(maximum_frontier_width(&[], &[]), 0);
    assert_eq!(maximum_frontier_width(&[0], &[vec![]]), 1);
    assert_eq!(
        maximum_frontier_width(&[0, 1, 1, 1], &[vec![1], vec![2], vec![3], vec![]]),
        1
    );
    assert_eq!(
        maximum_frontier_width(&[0, 1, 1, 2], &[vec![1, 2], vec![3], vec![3], vec![]]),
        2
    );
    assert_eq!(
        maximum_frontier_width(&[0, 1, 1, 1, 3], &[vec![1, 2, 3], vec![4], vec![4], vec![4], vec![]]),
        3
    );
    assert_eq!(
        maximum_frontier_width(&[0, 0, 0, 3], &[vec![3], vec![3], vec![3], vec![]]),
        3
    );
    assert_eq!(
        maximum_frontier_width(
            &[0, 1, 1, 0, 1, 1],
            &[vec![1, 2], vec![], vec![], vec![4, 5], vec![], vec![]]
        ),
        4
    );
    assert_eq!(maximum_frontier_width(&[0, 1, 1], &[vec![], vec![2], vec![1]]), 1);
}

#[test]
fn empty_and_cyclic_or_blocked_graphs_do_not_spin_or_panic() {
    let mut executor: ReadyExecutor<usize, usize> = ReadyExecutor::default();
    executor.prepare(Vec::new().into_iter(), &[]);
    executor.execute(&[], 0, |_| ReadyRoute::Worker, |job, _| job);
    assert!(executor.take_results().collect::<Vec<_>>().is_empty());

    // Pure cycle with zero roots (sequential and parallel width cases).
    for width in [0, 2] {
        let mut cyclic = ReadyExecutor::default();
        cyclic.prepare(vec![0usize, 1].into_iter(), &[1, 1]);
        cyclic.execute(&[vec![1], vec![0]], width, |_| ReadyRoute::Worker, |job, _| job);
    }

    // One unblocked root alongside a blocked cycle.
    let ran = Arc::new(AtomicUsize::new(0));
    let mut partial = ReadyExecutor::default();
    partial.prepare(vec![0usize, 1, 2].into_iter(), &[0, 1, 1]);
    {
        let ran = ran.clone();
        partial.execute(
            &[vec![], vec![2], vec![1]],
            2,
            |_| ReadyRoute::Worker,
            move |job, _| {
                assert_eq!(job, 0);
                ran.fetch_add(1, Ordering::SeqCst);
                job
            },
        );
    }
    assert_eq!(ran.load(Ordering::SeqCst), 1);
}

#[test]
fn worker_panic_stops_dependent_release_without_hanging() {
    for width in [1usize, 2usize] {
        let dependent_runs = Arc::new(AtomicUsize::new(0));
        let mut executor = ReadyExecutor::default();
        executor.prepare(vec![0usize, 1, 2].into_iter(), &[0, 1, 0]);
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
            executor.execute(
                &[vec![1], vec![], vec![]],
                width,
                |_| ReadyRoute::Worker,
                |job, _| {
                    if job == 0 {
                        panic!("worker boom");
                    }
                    if job == 1 {
                        dependent_runs.fetch_add(1, Ordering::SeqCst);
                    }
                    job
                },
            );
        }));

        assert!(result.is_err());
        assert_eq!(dependent_runs.load(Ordering::SeqCst), 0);
    }
}

#[cfg(feature = "parallel")]
#[test]
fn aborted_workers_skip_queued_jobs_and_caller_panic_stops_cleanly() {
    // 1. Queued worker sees `aborted` after sibling worker panics in a 2-thread pool.
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().unwrap();
    let executed_workers = Arc::new(AtomicUsize::new(0));
    let sentinel_received = Arc::new(AtomicBool::new(false));
    let (panicked_tx, panicked_rx) = mpsc::sync_channel(1);
    let panicked_rx = Mutex::new(panicked_rx);
    let panicked_tx = Mutex::new(Some(panicked_tx));

    let worker_panic = pool.install(|| {
        let mut executor = ReadyExecutor::default();
        executor.prepare(vec![0usize, 1, 2].into_iter(), &[0, 0, 0]);
        std::panic::catch_unwind(AssertUnwindSafe(|| {
            executor.execute(
                &[vec![], vec![], vec![]],
                3,
                |index| {
                    if index == 0 {
                        ReadyRoute::Caller
                    } else {
                        ReadyRoute::Worker
                    }
                },
                |job, _| {
                    if job == 0 {
                        let received = panicked_rx
                            .lock()
                            .unwrap()
                            .recv_timeout(Duration::from_secs(10))
                            .is_ok();
                        sentinel_received.store(received, Ordering::SeqCst);
                        return job;
                    }
                    // Queue a LIFO sentinel on the sole pool worker so it unblocks
                    // job 0 only after this panic unwinds and sets `aborted`.
                    if let Some(tx) = panicked_tx.lock().unwrap().take() {
                        rayon::spawn(move || {
                            let _ = tx.send(());
                        });
                    }
                    executed_workers.fetch_add(1, Ordering::SeqCst);
                    panic!("worker {job} failed");
                },
            );
        }))
    });
    assert!(worker_panic.is_err());
    assert!(sentinel_received.load(Ordering::SeqCst));
    assert_eq!(executed_workers.load(Ordering::SeqCst), 1);

    // 2. Caller panic aborts cleanly without releasing caller dependents.
    let dependent_runs = Arc::new(AtomicUsize::new(0));
    let mut executor = ReadyExecutor::default();
    executor.prepare(vec![0usize, 1, 2].into_iter(), &[0, 0, 1]);
    let caller_panic = std::panic::catch_unwind(AssertUnwindSafe(|| {
        executor.execute(
            &[vec![2], vec![], vec![]],
            2,
            |index| {
                if index == 1 {
                    ReadyRoute::Worker
                } else {
                    ReadyRoute::Caller
                }
            },
            |job, _| {
                if job == 0 {
                    panic!("caller boom");
                }
                if job == 2 {
                    dependent_runs.fetch_add(1, Ordering::SeqCst);
                }
                job
            },
        );
    }));
    assert!(caller_panic.is_err());
    assert_eq!(dependent_runs.load(Ordering::SeqCst), 0);
}

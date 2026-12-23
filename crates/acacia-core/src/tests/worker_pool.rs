use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;

use super::*;

/// A job that holds the pool's one worker until the returned sender sends or
/// drops.
fn hold_the_worker(pool: &WorkerPool) -> (JobHandle<()>, mpsc::Sender<()>) {
    let (release, released) = mpsc::channel::<()>();
    let held = pool
        .spawn(move || {
            let _ = released.recv();
        })
        .expect("the worker starts");
    (held, release)
}

#[test]
fn a_job_runs_on_a_worker_thread_and_answers_its_value() {
    let pool = WorkerPool::new("acacia-core-test-answer", 2);
    let caller = thread::current().id();
    let job = pool
        .spawn(|| (thread::current().id(), 6 * 7))
        .expect("the worker starts");
    let (worker, value) = job.wait().unwrap();
    assert_ne!(worker, caller);
    assert_eq!(value, 42);
}

#[test]
fn the_first_job_starts_the_workers_and_never_more_than_the_bound() {
    let pool = WorkerPool::new("acacia-core-test-bound", 2);
    assert_eq!(pool.worker_count(), 0);
    let jobs: Vec<_> = (0..50_u32)
        .map(|value| pool.spawn(move || value * 2).expect("the worker starts"))
        .collect();
    let bound = thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .saturating_sub(1)
        .clamp(1, 2);
    let workers = pool.worker_count();
    assert!(
        (1..=bound).contains(&workers),
        "{workers} workers started for a bound of {bound}"
    );
    for (value, job) in (0..50_u32).zip(jobs) {
        assert_eq!(job.wait(), Ok(value * 2));
    }
    assert_eq!(pool.worker_count(), workers);
}

#[test]
fn a_bound_of_zero_still_starts_one_worker() {
    let pool = WorkerPool::new("acacia-core-test-zero", 0);
    assert_eq!(pool.spawn(|| 1).expect("the worker starts").wait(), Ok(1));
    assert_eq!(pool.worker_count(), 1);
}

#[test]
fn a_job_whose_handle_drops_before_it_starts_never_runs() {
    let pool = WorkerPool::new("acacia-core-test-cancel", 1);
    let (held, release) = hold_the_worker(&pool);
    let ran = Arc::new(AtomicBool::new(false));
    let dropped = {
        let ran = Arc::clone(&ran);
        pool.spawn(move || ran.store(true, Ordering::Relaxed))
            .expect("the worker starts")
    };
    drop(dropped);
    let after = pool.spawn(|| 3).expect("the worker starts");
    drop(release);
    assert_eq!(held.wait(), Ok(()));
    // One worker takes jobs in order: the dropped one came before `after`.
    assert_eq!(after.wait(), Ok(3));
    assert!(!ran.load(Ordering::Relaxed), "a cancelled job ran");
}

#[test]
fn a_panicking_job_reports_it_and_its_worker_goes_on() {
    let pool = WorkerPool::new("acacia-core-test-panic", 1);
    let failed = pool
        .spawn(|| -> u32 { panic!("injected job panic") })
        .expect("the worker starts");
    let next = pool.spawn(|| 7_u32).expect("the worker starts");
    assert_eq!(failed.wait(), Err(JobPanicked));
    assert_eq!(next.wait(), Ok(7));
    assert_eq!(pool.worker_count(), 1);
}

#[test]
fn a_job_is_finished_only_once_it_has_run() {
    let pool = WorkerPool::new("acacia-core-test-finished", 1);
    let (held, release) = hold_the_worker(&pool);
    let queued = pool.spawn(|| 5).expect("the worker starts");
    assert!(!held.is_finished());
    assert!(!queued.is_finished());
    drop(release);
    let after = pool.spawn(|| ()).expect("the worker starts");
    assert_eq!(after.wait(), Ok(()));
    assert!(held.is_finished());
    assert!(queued.is_finished());
    assert_eq!(queued.wait(), Ok(5));
}

#[test]
fn a_dropped_pool_still_runs_the_jobs_it_queued() {
    let pool = WorkerPool::new("acacia-core-test-drop", 1);
    let (held, release) = hold_the_worker(&pool);
    let queued = pool.spawn(|| 9).expect("the worker starts");
    drop(pool);
    drop(release);
    assert_eq!(held.wait(), Ok(()));
    assert_eq!(queued.wait(), Ok(9));
}

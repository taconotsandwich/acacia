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

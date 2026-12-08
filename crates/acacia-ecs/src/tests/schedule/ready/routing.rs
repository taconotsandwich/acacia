#[cfg(feature = "parallel")]
use alloc::vec;
#[cfg(feature = "parallel")]
use alloc::vec::Vec;
#[cfg(feature = "parallel")]
use core::sync::atomic::{AtomicBool, Ordering};
#[cfg(feature = "parallel")]
use core::time::Duration;
#[cfg(feature = "parallel")]
use std::sync::{Mutex, mpsc};

#[cfg(feature = "parallel")]
use super::ReadyExecutor;
use super::{ReadyRoute, execute_ready};

#[test]
fn caller_jobs_run_on_calling_thread() {
    let caller_thread = std::thread::current().id();
    let outputs = execute_ready(
        alloc::vec![0, 1, 2, 3],
        &[0, 0, 0, 0],
        &[alloc::vec![], alloc::vec![], alloc::vec![], alloc::vec![]],
        |_| ReadyRoute::Caller,
        |job, route| {
            assert_eq!(route, ReadyRoute::Caller);
            assert_eq!(std::thread::current().id(), caller_thread);
            job
        },
    );

    assert_eq!(outputs, alloc::vec![0, 1, 2, 3]);
}

#[cfg(feature = "parallel")]
#[test]
fn caller_and_worker_roots_overlap_on_distinct_threads() {
    let caller_thread = std::thread::current().id();
    let (caller_tx, caller_rx) = mpsc::sync_channel(1);
    let (worker_tx, worker_rx) = mpsc::sync_channel(1);
    let caller_rx = Mutex::new(caller_rx);
    let worker_rx = Mutex::new(worker_rx);

    let outputs = execute_ready(
        vec![0, 1],
        &[0, 0],
        &[vec![], vec![]],
        |index| {
            if index == 0 {
                ReadyRoute::Caller
            } else {
                ReadyRoute::Worker
            }
        },
        |job, route| {
            if job == 0 {
                assert_eq!(route, ReadyRoute::Caller);
                assert_eq!(std::thread::current().id(), caller_thread);
                caller_tx.send(()).unwrap();
                worker_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(1))
                    .expect("worker root did not overlap caller root");
            } else {
                assert_eq!(route, ReadyRoute::Worker);
                assert_ne!(std::thread::current().id(), caller_thread);
                worker_tx.send(()).unwrap();
                caller_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(1))
                    .expect("caller root did not overlap worker root");
            }
            job
        },
    );

    assert_eq!(outputs, vec![0, 1]);
}

#[cfg(feature = "parallel")]
#[test]
fn caller_unlocks_workers_and_workers_unlock_caller() {
    let caller_thread = std::thread::current().id();
    let (tx_a, rx_a) = mpsc::sync_channel(1);
    let (tx_b, rx_b) = mpsc::sync_channel(1);
    let rx_a = Mutex::new(rx_a);
    let rx_b = Mutex::new(rx_b);
    let done = [
        AtomicBool::new(false),
        AtomicBool::new(false),
        AtomicBool::new(false),
        AtomicBool::new(false),
    ];

    let outputs = execute_ready(
        vec![0, 1, 2, 3],
        &[0, 1, 1, 2],
        &[vec![1, 2], vec![3], vec![3], vec![]],
        |index| match index {
            0 | 3 => ReadyRoute::Caller,
            1 | 2 => ReadyRoute::Worker,
            _ => unreachable!(),
        },
        |job, route| {
            match job {
                0 => {
                    assert_eq!(route, ReadyRoute::Caller);
                    assert_eq!(std::thread::current().id(), caller_thread);
                }
                1 => {
                    assert!(done[0].load(Ordering::Acquire));
                    assert_eq!(route, ReadyRoute::Worker);
                    assert_ne!(std::thread::current().id(), caller_thread);
                    tx_a.send(()).unwrap();
                    rx_b.lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(1))
                        .expect("worker 2 did not run concurrently");
                }
                2 => {
                    assert!(done[0].load(Ordering::Acquire));
                    assert_eq!(route, ReadyRoute::Worker);
                    assert_ne!(std::thread::current().id(), caller_thread);
                    tx_b.send(()).unwrap();
                    rx_a.lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(1))
                        .expect("worker 1 did not run concurrently");
                }
                3 => {
                    assert!(done[1].load(Ordering::Acquire));
                    assert!(done[2].load(Ordering::Acquire));
                    assert_eq!(route, ReadyRoute::Caller);
                    assert_eq!(std::thread::current().id(), caller_thread);
                }
                _ => unreachable!(),
            }
            done[job].store(true, Ordering::Release);
            job
        },
    );

    assert_eq!(outputs, vec![0, 1, 2, 3]);
}

#[cfg(feature = "parallel")]
#[test]
fn worker_releases_dependent_while_caller_waits_for_it() {
    let caller_thread = std::thread::current().id();
    let (done_tx, done_rx) = mpsc::sync_channel(1);
    let done_rx = Mutex::new(done_rx);

    let outputs = execute_ready(
        vec![0, 1, 2],
        &[0, 0, 1],
        &[vec![2], vec![], vec![]],
        |index| {
            if index == 1 {
                ReadyRoute::Caller
            } else {
                ReadyRoute::Worker
            }
        },
        |job, route| match job {
            0 => {
                assert_eq!(route, ReadyRoute::Worker);
                job
            }
            1 => {
                assert_eq!(route, ReadyRoute::Caller);
                assert_eq!(std::thread::current().id(), caller_thread);
                done_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(1))
                    .expect("dependent worker 2 was blocked behind caller 1");
                job
            }
            2 => {
                assert_eq!(route, ReadyRoute::Worker);
                assert_ne!(std::thread::current().id(), caller_thread);
                done_tx.send(()).unwrap();
                job
            }
            _ => unreachable!(),
        },
    );

    assert_eq!(outputs, vec![0, 1, 2]);
}

#[cfg(feature = "parallel")]
#[test]
fn worker_unlocking_both_caller_and_worker_keeps_them_concurrent() {
    let caller_thread = std::thread::current().id();
    let (tx, rx) = mpsc::sync_channel(1);
    let rx = Mutex::new(rx);

    let outputs = execute_ready(
        vec![0, 1, 2, 3],
        &[0, 0, 1, 1],
        &[vec![], vec![2, 3], vec![], vec![]],
        |index| {
            if index == 2 {
                ReadyRoute::Caller
            } else {
                ReadyRoute::Worker
            }
        },
        |job, route| match job {
            0 | 1 => {
                assert_eq!(route, ReadyRoute::Worker);
                job
            }
            2 => {
                assert_eq!(route, ReadyRoute::Caller);
                assert_eq!(std::thread::current().id(), caller_thread);
                rx.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(1))
                    .expect("sibling worker 3 did not run concurrently with caller 2");
                job
            }
            3 => {
                assert_eq!(route, ReadyRoute::Worker);
                assert_ne!(std::thread::current().id(), caller_thread);
                tx.send(()).unwrap();
                job
            }
            _ => unreachable!(),
        },
    );

    assert_eq!(outputs, vec![0, 1, 2, 3]);
}

#[cfg(feature = "parallel")]
#[test]
fn caller_unlocking_worker_while_other_caller_waits_runs_worker_concurrently() {
    let caller_thread = std::thread::current().id();
    let (tx, rx) = mpsc::sync_channel(1);
    let rx = Mutex::new(rx);

    // Dependents of 0: [2 (Caller), 1 (Worker)]. Because 2 is still in caller_ready,
    // 1 must be spawned onto a worker so 2 can wait on it.
    let outputs = execute_ready(
        vec![0, 1, 2],
        &[0, 1, 1],
        &[vec![1, 2], vec![], vec![]],
        |index| {
            if index == 1 {
                ReadyRoute::Worker
            } else {
                ReadyRoute::Caller
            }
        },
        |job, route| match job {
            0 => {
                assert_eq!(route, ReadyRoute::Caller);
                assert_eq!(std::thread::current().id(), caller_thread);
                job
            }
            1 => {
                assert_eq!(route, ReadyRoute::Worker);
                assert_ne!(std::thread::current().id(), caller_thread);
                tx.send(()).unwrap();
                job
            }
            2 => {
                assert_eq!(route, ReadyRoute::Caller);
                assert_eq!(std::thread::current().id(), caller_thread);
                rx.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(1))
                    .expect("worker 1 did not spawn while caller 2 was queued");
                job
            }
            _ => unreachable!(),
        },
    );

    assert_eq!(outputs, vec![0, 1, 2]);
}

#[cfg(feature = "parallel")]
#[test]
fn caller_unlocking_worker_while_active_worker_waits_spawns_new_worker() {
    let caller_thread = std::thread::current().id();
    let (worker_started_tx, worker_started_rx) = mpsc::sync_channel(1);
    let (worker_done_tx, worker_done_rx) = mpsc::sync_channel(1);
    let worker_started_rx = Mutex::new(worker_started_rx);
    let worker_done_rx = Mutex::new(worker_done_rx);

    // 0 (Caller) waits until 1 (Worker) is active, then unlocks 2 (Worker);
    // 1 waits for 2 so 2 must be spawned while 1 is running.
    let outputs = execute_ready(
        vec![0, 1, 2],
        &[0, 0, 1],
        &[vec![2], vec![], vec![]],
        |index| {
            if index == 0 {
                ReadyRoute::Caller
            } else {
                ReadyRoute::Worker
            }
        },
        |job, route| match job {
            0 => {
                assert_eq!(route, ReadyRoute::Caller);
                assert_eq!(std::thread::current().id(), caller_thread);
                worker_started_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(1))
                    .expect("worker 1 did not start");
                job
            }
            1 => {
                assert_eq!(route, ReadyRoute::Worker);
                assert_ne!(std::thread::current().id(), caller_thread);
                worker_started_tx.send(()).unwrap();
                worker_done_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(1))
                    .expect("worker 2 did not run while worker 1 was active");
                job
            }
            2 => {
                assert_eq!(route, ReadyRoute::Worker);
                assert_ne!(std::thread::current().id(), caller_thread);
                worker_done_tx.send(()).unwrap();
                job
            }
            _ => unreachable!(),
        },
    );

    assert_eq!(outputs, vec![0, 1, 2]);
}

#[cfg(feature = "parallel")]
#[test]
fn lone_worker_frontier_runs_on_calling_thread() {
    let caller_thread = std::thread::current().id();
    let (tx0, rx0) = mpsc::sync_channel(1);
    let (tx1, rx1) = mpsc::sync_channel(1);
    let rx0 = Mutex::new(rx0);
    let rx1 = Mutex::new(rx1);

    // [0 (Worker), 1 (Worker)] -> 2 (Worker): 0 and 1 run on workers, and the lone
    // join job 2 runs on the calling thread.
    let outputs = execute_ready(
        vec![0, 1, 2],
        &[0, 0, 2],
        &[vec![2], vec![2], vec![]],
        |_| ReadyRoute::Worker,
        |job, route| match job {
            0 => {
                assert_eq!(route, ReadyRoute::Worker);
                assert_ne!(std::thread::current().id(), caller_thread);
                tx0.send(()).unwrap();
                rx1.lock().unwrap().recv_timeout(Duration::from_secs(1)).unwrap();
                job
            }
            1 => {
                assert_eq!(route, ReadyRoute::Worker);
                assert_ne!(std::thread::current().id(), caller_thread);
                tx1.send(()).unwrap();
                rx0.lock().unwrap().recv_timeout(Duration::from_secs(1)).unwrap();
                job
            }
            2 => {
                assert_eq!(route, ReadyRoute::Caller);
                assert_eq!(std::thread::current().id(), caller_thread);
                job
            }
            _ => unreachable!(),
        },
    );

    assert_eq!(outputs, vec![0, 1, 2]);
}

#[cfg(feature = "parallel")]
#[test]
fn worker_unlocking_multiple_workers_spawns_and_overlaps_siblings() {
    let (tx1, rx1) = mpsc::sync_channel(1);
    let (tx2, rx2) = mpsc::sync_channel(1);
    let rx1 = Mutex::new(rx1);
    let rx2 = Mutex::new(rx2);

    // 0 (Worker) alongside 3 (Worker) ensures 0 runs on a worker; 0 unlocks [1, 2]
    // which must overlap with each other.
    let outputs = execute_ready(
        vec![0, 1, 2, 3],
        &[0, 1, 1, 0],
        &[vec![1, 2], vec![], vec![], vec![]],
        |_| ReadyRoute::Worker,
        |job, _| match job {
            1 => {
                tx1.send(()).unwrap();
                rx2.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(1))
                    .expect("sibling worker 2 did not overlap 1");
                job
            }
            2 => {
                tx2.send(()).unwrap();
                rx1.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(1))
                    .expect("sibling worker 1 did not overlap 2");
                job
            }
            _ => job,
        },
    );

    assert_eq!(outputs, vec![0, 1, 2, 3]);
}

#[test]
fn serial_graph_with_worker_route_runs_on_calling_thread() {
    let caller_thread = std::thread::current().id();
    let outputs = execute_ready(
        alloc::vec![0, 1, 2],
        &[0, 1, 1],
        &[alloc::vec![1], alloc::vec![2], alloc::vec![]],
        |_| ReadyRoute::Worker,
        |job, route| {
            assert_eq!(route, ReadyRoute::Caller);
            assert_eq!(std::thread::current().id(), caller_thread);
            job
        },
    );

    assert_eq!(outputs, alloc::vec![0, 1, 2]);
}

#[cfg(feature = "parallel")]
#[test]
fn nested_single_worker_pool_uses_sequential_caller_route() {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let outputs = pool.install(|| {
        let pool_thread = std::thread::current().id();
        execute_ready(
            vec![0, 1],
            &[0, 0],
            &[vec![], vec![]],
            |_| ReadyRoute::Worker,
            |job, route| {
                assert_eq!(route, ReadyRoute::Caller);
                assert_eq!(std::thread::current().id(), pool_thread);
                job
            },
        )
    });

    assert_eq!(outputs, vec![0, 1]);
}

#[cfg(not(feature = "parallel"))]
#[test]
fn sequential_build_runs_wide_worker_graph_on_calling_thread() {
    let caller_thread = std::thread::current().id();
    let outputs = execute_ready(
        alloc::vec![0, 1, 2, 3],
        &[0, 1, 1, 2],
        &[alloc::vec![1, 2], alloc::vec![3], alloc::vec![3], alloc::vec![]],
        |_| ReadyRoute::Worker,
        |job, route| {
            assert_eq!(route, ReadyRoute::Caller);
            assert_eq!(std::thread::current().id(), caller_thread);
            job
        },
    );

    assert_eq!(outputs, alloc::vec![0, 1, 2, 3]);
}

#[cfg(feature = "parallel")]
#[test]
fn maximum_frontier_width_one_runs_worker_routed_jobs_on_caller_thread() {
    let caller_thread = std::thread::current().id();
    let mut executor = ReadyExecutor::default();
    executor.prepare(vec![0, 1].into_iter(), &[0, 0]);
    executor.execute(
        &[vec![], vec![]],
        1,
        |_| ReadyRoute::Worker,
        |_, route| (route, std::thread::current().id()),
    );

    let results: Vec<_> = executor.take_results().collect();
    assert_eq!(
        results,
        vec![(ReadyRoute::Caller, caller_thread), (ReadyRoute::Caller, caller_thread)]
    );
}

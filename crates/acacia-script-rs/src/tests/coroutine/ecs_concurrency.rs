use super::*;

use core::sync::atomic::AtomicUsize;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Rendezvous {
    arrived: Mutex<usize>,
    changed: Condvar,
    overlapped: AtomicBool,
}

impl Rendezvous {
    fn meet(&self) {
        let mut arrived = self.arrived.lock().unwrap();
        *arrived += 1;
        self.changed.notify_all();
        if *arrived == 2 {
            self.overlapped.store(true, Ordering::SeqCst);
            return;
        }
        let (mut arrived, _) = self
            .changed
            .wait_timeout_while(arrived, Duration::from_secs(2), |count| *count < 2)
            .unwrap();
        if *arrived < 2 {
            // Mark the first participant finished. A later arrival cannot fake overlap.
            *arrived = 10;
        }
    }
}

fn check_disjoint(workers: usize, parallel: bool) {
    let (mut world, registry, entities, columns) = setup(false);
    let polls = Arc::new(Rendezvous::default());
    let requests = Arc::new(Rendezvous::default());
    let mut handles = Vec::new();
    for i in 0..2 {
        let polls = polls.clone();
        let requests = requests.clone();
        handles.push(
            world
                .get_component::<Coroutines>(entities[i])
                .unwrap()
                .spawn(columns[i], |slot| async move {
                    polls.meet();
                    slot.request(move |cx| {
                        requests.meet();
                        if i == 0 {
                            cx.get_mut::<Left>().unwrap().value += 1;
                        } else {
                            cx.get_mut::<Right>().unwrap().value += 1;
                        }
                    })
                    .await;
                }),
        );
    }
    let mut schedule = schedule(registry);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .build()
        .unwrap();
    pool.install(|| schedule.run_once(&mut world));
    assert_eq!(
        polls.overlapped.load(Ordering::SeqCst),
        parallel,
        "future polls follow the executor"
    );
    assert_eq!(
        requests.overlapped.load(Ordering::SeqCst),
        parallel,
        "world requests follow the executor"
    );
    assert!(handles
        .iter()
        .all(|handle| handle.status() == CoroutineStatus::Completed));
    assert_eq!(
        crate::test_support::script::<Left>(&world, entities[0], columns[0]).value,
        1
    );
    assert_eq!(
        crate::test_support::script::<Right>(&world, entities[1], columns[1]).value,
        1
    );
}

#[test]
fn coroutine_systems_work_in_a_single_worker_pool() {
    check_disjoint(1, false);
}

#[test]
#[ignore = "requires the isolated sequential/parallel Cargo feature matrix"]
fn disjoint_coroutine_polls_and_world_requests_follow_the_selected_executor() {
    let parallel = match std::env::var("ACACIA_TEST_SCRIPT_EXECUTOR").as_deref() {
        Ok("parallel") => true,
        Ok("sequential") => false,
        _ => panic!("set ACACIA_TEST_SCRIPT_EXECUTOR to parallel or sequential"),
    };
    check_disjoint(2, parallel);
}

#[test]
fn conflicting_coroutine_writers_serialize_in_execution_order() {
    let (mut world, registry, entities, columns) = setup(true);
    let running = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::new();
    for i in 0..2 {
        let running = running.clone();
        handles.push(
            world
                .get_component::<Coroutines>(entities[i])
                .unwrap()
                .spawn(columns[i], |slot| async move {
                    slot.request(move |cx| {
                        assert_eq!(running.fetch_add(1, Ordering::SeqCst), 0);
                        let mut counter = cx.resource_mut::<Counter>().unwrap();
                        let before = counter.value;
                        let deadline = Instant::now() + Duration::from_millis(5);
                        while Instant::now() < deadline {
                            core::hint::spin_loop();
                        }
                        counter.value = before + 1;
                        counter.order.push(i as u32);
                        assert_eq!(running.fetch_sub(1, Ordering::SeqCst), 1);
                    })
                    .await;
                }),
        );
    }
    let mut schedule = schedule(registry);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(2)
        .build()
        .unwrap();
    pool.install(|| schedule.run_once(&mut world));
    assert!(handles
        .iter()
        .all(|handle| handle.status() == CoroutineStatus::Completed));
    let counter = world.get_resource::<Counter>().unwrap();
    assert_eq!(counter.value, 2);
    assert_eq!(counter.order, [0, 1]);
}

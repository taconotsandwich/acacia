use super::*;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use core::time::Duration;
use std::sync::{Condvar, Mutex};
use std::time::Instant;

#[derive(Default)]
pub(super) struct Probe {
    arrived: Mutex<usize>,
    changed: Condvar,
    overlap: AtomicBool,
    running: AtomicUsize,
    conflicting: bool,
}
impl Probe {
    pub fn run(&self, cx: &mut ScriptCtx<'_>) {
        if self.conflicting {
            assert_eq!(self.running.fetch_add(1, Ordering::SeqCst), 0);
            let mut counter = cx.resource_mut::<Counter>().unwrap();
            let before = counter.0;
            let until = Instant::now() + Duration::from_millis(5);
            while Instant::now() < until {
                core::hint::spin_loop();
            }
            counter.0 = before + 1;
            assert_eq!(self.running.fetch_sub(1, Ordering::SeqCst), 1);
        } else {
            let mut count = self.arrived.lock().unwrap();
            *count += 1;
            self.changed.notify_all();
            if *count == 2 {
                self.overlap.store(true, Ordering::SeqCst);
                return;
            }
            let (mut count, _) = self
                .changed
                .wait_timeout_while(count, Duration::from_secs(2), |n| *n < 2)
                .unwrap();
            if *count < 2 {
                *count = 10;
            }
        }
    }
}

#[test]
#[ignore = "requires the isolated sequential/parallel Cargo feature matrix"]
fn disjoint_behavior_components_follow_the_selected_executor() {
    let parallel = match std::env::var("ACACIA_TEST_SCRIPT_EXECUTOR").as_deref() {
        Ok("parallel") => true,
        Ok("sequential") => false,
        _ => panic!("set executor mode"),
    };
    let mut f = Fixture::new(true, false);
    let probe = Arc::new(Probe::default());
    let handles = [
        f.start(0, Mode::Parallel(probe.clone())),
        f.start(1, Mode::Parallel(probe.clone())),
    ];
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(2)
        .build()
        .unwrap();
    pool.install(|| f.schedule.run_once(&mut f.world));
    assert_eq!(probe.overlap.load(Ordering::SeqCst), parallel);
    assert!(
        handles
            .iter()
            .all(|h| h.status() == BehaviorStatus::Completed)
    );
    assert_eq!((f.state(0).value, f.state(1).value), (1, 1));
}
#[test]
fn conflicting_component_behaviors_serialize_resource_updates() {
    let mut f = Fixture::new(true, true);
    let probe = Arc::new(Probe {
        conflicting: true,
        ..Default::default()
    });
    let handles = [
        f.start(0, Mode::Parallel(probe.clone())),
        f.start(1, Mode::Parallel(probe)),
    ];
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(2)
        .build()
        .unwrap();
    pool.install(|| f.schedule.run_once(&mut f.world));
    assert_eq!(f.world.get_resource::<Counter>().unwrap().0, 2);
    assert!(
        handles
            .iter()
            .all(|h| h.status() == BehaviorStatus::Completed)
    );
}

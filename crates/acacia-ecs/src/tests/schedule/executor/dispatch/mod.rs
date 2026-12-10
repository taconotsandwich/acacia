#[cfg(feature = "parallel")]
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::resource::Resource;
use crate::system::param::ResMut;

use super::*;

mod determinism;

struct DispatchCounter(u32);

impl Resource for DispatchCounter {}

#[cfg(feature = "parallel")]
struct NamedTaskSystem<F> {
    name: &'static str,
    access: Access,
    task: F,
}

#[cfg(feature = "parallel")]
impl<F> NamedTaskSystem<F> {
    fn new(name: &'static str, task: F) -> Self {
        Self {
            name,
            access: Access::new(),
            task,
        }
    }
}

#[cfg(feature = "parallel")]
impl<F: FnMut() + Send + Sync + 'static> System for NamedTaskSystem<F> {
    fn name(&self) -> &str {
        self.name
    }

    fn access(&self) -> &Access {
        &self.access
    }

    fn run_shared(&mut self, _world: WorldAccess<'_>) {
        (self.task)();
    }

    fn initialize(&mut self, _world: &mut World) {}
}

#[test]
fn multi_segment_barriers_flush_commands_and_isolate_segments() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    world.insert_resource(DispatchCounter(0));
    let mut executor = PhaseExecutor::new();

    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("e0", move |world| {
            world.spawn();
            log.lock().unwrap().push("e0".to_string());
        });
    }
    {
        let log = log.clone();
        executor.add_system_to_set(
            "d1",
            Box::new(
                (move |mut commands: Commands, mut counter: ResMut<DispatchCounter>| {
                    counter.0 += 1;
                    commands.spawn_empty();
                    log.lock().unwrap().push("d1".to_string());
                })
                .into_system(),
            ),
        );
    }
    {
        let log = log.clone();
        executor.add_system_to_set(
            "d2",
            Box::new(
                (move |mut commands: Commands| {
                    commands.spawn_empty();
                    log.lock().unwrap().push("d2".to_string());
                })
                .into_system(),
            ),
        );
    }
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("e3", move |world| {
            let alive = world.alive_count();
            let count = world.resource::<DispatchCounter>().0;
            log.lock().unwrap().push(format!("e3:{alive}:{count}"));
        });
    }
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("e4", move |world| {
            let alive = world.alive_count();
            log.lock().unwrap().push(format!("e4:{alive}"));
        });
    }
    {
        let log = log.clone();
        executor.add_system_to_set(
            "d5",
            Box::new(
                (move |mut commands: Commands, mut counter: ResMut<DispatchCounter>| {
                    counter.0 += 1;
                    commands.spawn_empty();
                    log.lock().unwrap().push("d5".to_string());
                })
                .into_system(),
            ),
        );
    }
    {
        let log = log.clone();
        executor.add_system_to_set(
            "d6",
            Box::new(
                (move |mut commands: Commands| {
                    commands.spawn_empty();
                    log.lock().unwrap().push("d6".to_string());
                })
                .into_system(),
            ),
        );
    }
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("e7", move |world| {
            let alive = world.alive_count();
            let count = world.resource::<DispatchCounter>().0;
            log.lock().unwrap().push(format!("e7:{alive}:{count}"));
        });
    }
    {
        let log = log.clone();
        executor.add_system_to_set(
            "d8",
            Box::new(
                (move |mut commands: Commands| {
                    commands.spawn_empty();
                    log.lock().unwrap().push("d8".to_string());
                })
                .into_system(),
            ),
        );
    }
    {
        let log = log.clone();
        executor.add_system_to_set(
            "d9",
            Box::new(
                (move |mut commands: Commands| {
                    commands.spawn_empty();
                    log.lock().unwrap().push("d9".to_string());
                })
                .into_system(),
            ),
        );
    }

    executor.configure_set_order("e0", "d1");
    executor.configure_set_order("e0", "d2");
    executor.configure_set_order("d1", "e3");
    executor.configure_set_order("d2", "e3");
    executor.configure_set_order("e3", "e4");
    executor.configure_set_order("e4", "d5");
    executor.configure_set_order("e4", "d6");
    executor.configure_set_order("d5", "e7");
    executor.configure_set_order("d6", "e7");
    executor.configure_set_order("e7", "d8");
    executor.configure_set_order("e7", "d9");

    executor.initialize(&mut world);
    executor.run(&mut world);

    let entries = log.lock().unwrap();
    assert_eq!(entries.len(), 10);
    assert_eq!(entries[0], "e0");
    assert!(entries[1..3].contains(&"d1".to_string()));
    assert!(entries[1..3].contains(&"d2".to_string()));
    assert_eq!(entries[3], "e3:3:1");
    assert_eq!(entries[4], "e4:3");
    assert!(entries[5..7].contains(&"d5".to_string()));
    assert!(entries[5..7].contains(&"d6".to_string()));
    assert_eq!(entries[7], "e7:5:2");
    assert!(entries[8..10].contains(&"d8".to_string()));
    assert!(entries[8..10].contains(&"d9".to_string()));
    assert_eq!(world.alive_count(), 7);
    assert_eq!(world.resource::<DispatchCounter>().0, 2);
}

#[cfg(feature = "parallel")]
#[test]
fn intra_segment_caller_and_worker_dependencies_overlap_in_both_directions() {
    let schedule_thread = std::thread::current().id();
    let caller_root_done = Arc::new(AtomicBool::new(false));
    let worker_root_done = Arc::new(AtomicBool::new(false));
    let worker_after_caller_done = Arc::new(AtomicBool::new(false));
    let worker_chain_done = Arc::new(AtomicBool::new(false));
    let final_caller_ran = Arc::new(AtomicBool::new(false));
    let (tx_a, rx_a) = sync_channel(1);
    let (tx_b, rx_b) = sync_channel(1);
    let rx_a = Arc::new(Mutex::new(rx_a));
    let rx_b = Arc::new(Mutex::new(rx_b));

    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    {
        let caller_root_done = caller_root_done.clone();
        executor.add_schedule_thread_system_to_set(
            "caller-root",
            Box::new(
                (move || {
                    assert_eq!(std::thread::current().id(), schedule_thread);
                    caller_root_done.store(true, Ordering::Release);
                })
                .into_system(),
            ),
        );
    }
    {
        let caller_root_done = caller_root_done.clone();
        let worker_after_caller_done = worker_after_caller_done.clone();
        let rx_b = rx_b.clone();
        executor.add_system_to_set(
            "worker-after-caller",
            Box::new(
                (move || {
                    assert!(caller_root_done.load(Ordering::Acquire));
                    assert_ne!(std::thread::current().id(), schedule_thread);
                    tx_a.send(()).unwrap();
                    rx_b.lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(2))
                        .expect("worker sibling did not overlap worker unlocked by caller");
                    worker_after_caller_done.store(true, Ordering::Release);
                })
                .into_system(),
            ),
        );
    }
    {
        let worker_root_done = worker_root_done.clone();
        executor.add_system_to_set(
            "worker-root",
            Box::new(
                (move || {
                    assert_ne!(std::thread::current().id(), schedule_thread);
                    worker_root_done.store(true, Ordering::Release);
                })
                .into_system(),
            ),
        );
    }
    {
        let worker_root_done = worker_root_done.clone();
        let worker_chain_done = worker_chain_done.clone();
        let rx_a = rx_a.clone();
        executor.add_system_to_set(
            "worker-chain",
            Box::new(
                (move || {
                    assert!(worker_root_done.load(Ordering::Acquire));
                    assert_ne!(std::thread::current().id(), schedule_thread);
                    tx_b.send(()).unwrap();
                    rx_a.lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(2))
                        .expect("worker unlocked by caller did not overlap worker sibling");
                    worker_chain_done.store(true, Ordering::Release);
                })
                .into_system(),
            ),
        );
    }
    {
        let worker_after_caller_done = worker_after_caller_done.clone();
        let worker_chain_done = worker_chain_done.clone();
        let final_caller_ran = final_caller_ran.clone();
        executor.add_schedule_thread_system_to_set(
            "final-caller",
            Box::new(
                (move || {
                    assert_eq!(std::thread::current().id(), schedule_thread);
                    assert!(worker_after_caller_done.load(Ordering::Acquire));
                    assert!(worker_chain_done.load(Ordering::Acquire));
                    final_caller_ran.store(true, Ordering::Release);
                })
                .into_system(),
            ),
        );
    }

    executor.configure_set_order("caller-root", "worker-after-caller");
    executor.configure_set_order("worker-root", "worker-chain");
    executor.configure_set_order("worker-after-caller", "final-caller");
    executor.configure_set_order("worker-chain", "final-caller");

    executor.initialize(&mut world);
    executor.run(&mut world);

    assert!(final_caller_ran.load(Ordering::Acquire));
}

#[cfg(feature = "parallel")]
#[test]
fn caller_waiting_on_worker_chain_completes_without_central_bottleneck() {
    let schedule_thread = std::thread::current().id();
    let (done_tx, done_rx) = sync_channel(1);
    let done_rx = Arc::new(Mutex::new(done_rx));
    let chain_steps = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    for step in 0..3 {
        let set = format!("chain-{step}");
        let chain_steps = chain_steps.clone();
        let done_tx = (step == 2).then(|| done_tx.clone());
        executor.add_system_to_set(
            &set,
            Box::new(
                (move || {
                    assert_ne!(std::thread::current().id(), schedule_thread);
                    assert_eq!(chain_steps.fetch_add(1, Ordering::SeqCst), step);
                    if let Some(tx) = &done_tx {
                        tx.send(()).unwrap();
                    }
                })
                .into_system(),
            ),
        );
        if step > 0 {
            executor.configure_set_order(&format!("chain-{}", step - 1), &set);
        }
    }
    executor.add_schedule_thread_system_to_set(
        "caller-observer",
        Box::new(
            (move || {
                assert_eq!(std::thread::current().id(), schedule_thread);
                done_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(2))
                    .expect("worker chain stalled behind blocked caller node");
            })
            .into_system(),
        ),
    );

    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(chain_steps.load(Ordering::SeqCst), 3);
}

#[cfg(feature = "parallel")]
#[test]
fn worker_fan_out_and_join_complete_without_deadlock() {
    let schedule_thread = std::thread::current().id();
    let branch_done = Arc::new(AtomicUsize::new(0));
    let join_ran = Arc::new(AtomicBool::new(false));
    let (tx_a, rx_a) = sync_channel(1);
    let (tx_b, rx_b) = sync_channel(1);
    let rx_a = Arc::new(Mutex::new(rx_a));
    let rx_b = Arc::new(Mutex::new(rx_b));
    let (join_tx, join_rx) = sync_channel(1);
    let join_rx = Arc::new(Mutex::new(join_rx));

    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system_to_set("root", Box::new((|| {}).into_system()));
    executor.add_schedule_thread_system_to_set(
        "caller-gate",
        Box::new(
            (move || {
                assert_eq!(std::thread::current().id(), schedule_thread);
                join_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(2))
                    .expect("worker fan-out join stalled behind caller gate");
            })
            .into_system(),
        ),
    );

    for branch in 0..4 {
        let set = format!("branch-{branch}");
        let branch_done = branch_done.clone();
        let tx_a = (branch == 0).then(|| tx_a.clone());
        let rx_b = (branch == 0).then(|| rx_b.clone());
        let tx_b = (branch == 1).then(|| tx_b.clone());
        let rx_a = (branch == 1).then(|| rx_a.clone());
        executor.add_system_to_set(
            &set,
            Box::new(
                (move || {
                    assert_ne!(std::thread::current().id(), schedule_thread);
                    if let (Some(tx), Some(rx)) = (&tx_a, &rx_b) {
                        tx.send(()).unwrap();
                        rx.lock()
                            .unwrap()
                            .recv_timeout(Duration::from_secs(2))
                            .expect("fan-out sibling 1 did not overlap 0");
                    }
                    if let (Some(tx), Some(rx)) = (&tx_b, &rx_a) {
                        tx.send(()).unwrap();
                        rx.lock()
                            .unwrap()
                            .recv_timeout(Duration::from_secs(2))
                            .expect("fan-out sibling 0 did not overlap 1");
                    }
                    branch_done.fetch_add(1, Ordering::SeqCst);
                })
                .into_system(),
            ),
        );
        executor.configure_set_order("root", &set);
        executor.configure_set_order(&set, "join");
    }

    {
        let branch_done = branch_done.clone();
        let join_ran = join_ran.clone();
        executor.add_system_to_set(
            "join",
            Box::new(
                (move || {
                    assert_ne!(std::thread::current().id(), schedule_thread);
                    assert_eq!(branch_done.load(Ordering::SeqCst), 4);
                    join_ran.store(true, Ordering::Release);
                    join_tx.send(()).unwrap();
                })
                .into_system(),
            ),
        );
    }

    executor.initialize(&mut world);
    executor.run(&mut world);

    assert!(join_ran.load(Ordering::Acquire));
}

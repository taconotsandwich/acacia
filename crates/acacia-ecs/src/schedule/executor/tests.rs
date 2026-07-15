use super::*;
use crate::command::Commands;
use crate::system::function_system::IntoSystem;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc::sync_channel,
    Arc, Mutex,
};
use std::time::Duration;

struct InitCountingSystem {
    initializes: Arc<AtomicUsize>,
    runs: Arc<AtomicUsize>,
    access: Access,
}

struct LoggingSystem {
    value: &'static str,
    log: Arc<Mutex<Vec<&'static str>>>,
    access: Access,
}

impl LoggingSystem {
    fn new(value: &'static str, log: Arc<Mutex<Vec<&'static str>>>) -> Self {
        Self {
            value,
            log,
            access: Access::new(),
        }
    }
}

impl System for LoggingSystem {
    fn name(&self) -> &str {
        self.value
    }

    fn access(&self) -> &Access {
        &self.access
    }

    unsafe fn run_unsafe(&mut self, _world: UnsafeWorldCell<'_>) {
        self.log.lock().unwrap().push(self.value);
    }

    fn initialize(&mut self, _world: &mut World) {}
}

impl InitCountingSystem {
    fn new(initializes: Arc<AtomicUsize>, runs: Arc<AtomicUsize>) -> Self {
        Self {
            initializes,
            runs,
            access: Access::new(),
        }
    }
}

impl System for InitCountingSystem {
    fn name(&self) -> &str {
        "InitCountingSystem"
    }

    fn access(&self) -> &Access {
        &self.access
    }

    unsafe fn run_unsafe(&mut self, _world: UnsafeWorldCell<'_>) {
        self.runs.fetch_add(1, Ordering::SeqCst);
    }

    fn initialize(&mut self, _world: &mut World) {
        self.initializes.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn rebuilding_graph_after_adding_system_does_not_reinitialize_old_systems() {
    let first_initializes = Arc::new(AtomicUsize::new(0));
    let first_runs = Arc::new(AtomicUsize::new(0));
    let second_initializes = Arc::new(AtomicUsize::new(0));
    let second_runs = Arc::new(AtomicUsize::new(0));

    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system(Box::new(InitCountingSystem::new(
        first_initializes.clone(),
        first_runs.clone(),
    )));
    executor.initialize(&mut world);
    executor.run(&mut world);

    executor.add_schedule_thread_system(Box::new(InitCountingSystem::new(
        second_initializes.clone(),
        second_runs.clone(),
    )));
    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(first_initializes.load(Ordering::SeqCst), 1);
    assert_eq!(second_initializes.load(Ordering::SeqCst), 1);
    assert_eq!(first_runs.load(Ordering::SeqCst), 2);
    assert_eq!(second_runs.load(Ordering::SeqCst), 1);
}

#[test]
fn keyed_upsert_replaces_in_place_and_remove_reconciles() {
    let key = ScheduleNodeKey::new(4, 9);
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.set_parallel(false);

    assert!(executor.upsert_system(
        key,
        "managed",
        ExecutionPlacement::ScheduleThread,
        Box::new(LoggingSystem::new("first", log.clone())),
    ));
    executor.add_system(Box::new(LoggingSystem::new("ordinary", log.clone())));
    executor.initialize(&mut world);
    executor.run(&mut world);

    assert!(!executor.upsert_system(
        key,
        "managed",
        ExecutionPlacement::ScheduleThread,
        Box::new(LoggingSystem::new("replacement", log.clone())),
    ));
    executor.initialize(&mut world);
    executor.run(&mut world);

    assert!(executor.contains_node(key));
    assert!(executor.remove_node(key));
    assert!(!executor.remove_node(key));
    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(
        *log.lock().unwrap(),
        vec!["first", "ordinary", "replacement", "ordinary", "ordinary"]
    );
}

#[test]
fn allocator_and_structural_allocation_access_build_scheduler_edge() {
    let mut first = Access::new();
    first.add_entity_allocator_write();
    first.add_world_structural_allocation_write();

    let mut second = Access::new();
    second.add_entity_allocator_write();
    second.add_world_structural_allocation_write();

    let graph = SystemGraph::build(&[&first, &second], &[false, false]);
    assert_eq!(graph.in_degree(0), 0);
    assert_eq!(graph.in_degree(1), 1);
    assert_eq!(graph.dependencies(1), &[0]);
}

#[test]
fn set_ordering_edges_cover_all_systems_in_ordered_sets() {
    let mut executor = PhaseExecutor::new();
    executor.configure_set_order("A", "B");
    executor.configure_set_order("B", "C");

    let make_system = || {
        Box::new(InitCountingSystem::new(
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicUsize::new(0)),
        )) as Box<dyn System>
    };
    executor.add_system_to_set("A", make_system());
    executor.add_system_to_set("A", make_system());
    executor.add_system_to_set("B", make_system());
    executor.add_system_to_set("C", make_system());
    executor.add_system_to_set("B", make_system());

    let edges = executor.set_ordering_edges();

    assert_eq!(edges, vec![(0, 2), (0, 4), (1, 2), (1, 4), (2, 3), (4, 3)]);
}

#[test]
fn exclusive_systems_honor_set_ordering() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("C", Box::new(move |_| log.lock().unwrap().push("C")));
    }
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("B", Box::new(move |_| log.lock().unwrap().push("B")));
    }
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("A", Box::new(move |_| log.lock().unwrap().push("A")));
    }

    executor.configure_set_order("A", "B");
    executor.configure_set_order("B", "C");
    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(*log.lock().unwrap(), vec!["A", "B", "C"]);
}

#[test]
fn world_exclusive_defaults_to_phase_tail() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    executor.add_system(Box::new(LoggingSystem::new("native-a", log.clone())));
    {
        let log = log.clone();
        executor.add_exclusive_system(Box::new(move |_| {
            log.lock().unwrap().push("exclusive");
        }));
    }
    executor.add_system(Box::new(LoggingSystem::new("native-b", log.clone())));

    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(
        *log.lock().unwrap(),
        vec!["native-a", "native-b", "exclusive"]
    );
}

#[test]
fn set_ordering_crosses_native_and_exclusive_nodes() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    executor.add_system_to_set("C", Box::new(LoggingSystem::new("C", log.clone())));
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("B", Box::new(move |_| log.lock().unwrap().push("B")));
    }
    executor.add_system_to_set("A", Box::new(LoggingSystem::new("A", log.clone())));
    executor.configure_set_order("A", "B");
    executor.configure_set_order("B", "C");

    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(*log.lock().unwrap(), vec!["A", "B", "C"]);
}

#[test]
fn world_exclusive_tail_flushes_all_declared_commands() {
    fn spawn(mut commands: Commands) {
        commands.spawn_empty();
    }

    let observed = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    executor.add_system(Box::new(spawn.into_system()));
    {
        let observed = observed.clone();
        executor.add_exclusive_system(Box::new(move |world| {
            observed.lock().unwrap().push(world.alive_count());
        }));
    }
    executor.add_system(Box::new(spawn.into_system()));
    {
        let observed = observed.clone();
        executor.add_exclusive_system(Box::new(move |world| {
            observed.lock().unwrap().push(world.alive_count());
        }));
    }

    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(*observed.lock().unwrap(), vec![2, 2]);
    assert_eq!(world.alive_count(), 2);
}

#[test]
#[should_panic(expected = "cycle detected in system set ordering constraints")]
fn mixed_kind_set_cycle_is_rejected_during_initialization() {
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system_to_set(
        "A",
        Box::new(LoggingSystem::new("A", Arc::new(Mutex::new(Vec::new())))),
    );
    executor.add_exclusive_system_to_set("B", Box::new(|_| {}));
    executor.configure_set_order("A", "B");
    executor.configure_set_order("B", "A");

    executor.initialize(&mut world);
}

#[test]
fn placements_and_access_modes_share_set_ordering() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    executor.add_system_to_set(
        "worker-a",
        Box::new(LoggingSystem::new("parallel-a", log.clone())),
    );
    executor.add_schedule_thread_system_to_set(
        "schedule-thread",
        Box::new(LoggingSystem::new("serial", log.clone())),
    );
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set(
            "world-exclusive",
            Box::new(move |_| log.lock().unwrap().push("exclusive")),
        );
    }
    executor.add_system_to_set(
        "worker-b",
        Box::new(LoggingSystem::new("parallel-b", log.clone())),
    );

    executor.configure_set_order("worker-a", "schedule-thread");
    executor.configure_set_order("schedule-thread", "world-exclusive");
    executor.configure_set_order("world-exclusive", "worker-b");
    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(
        *log.lock().unwrap(),
        vec!["parallel-a", "serial", "exclusive", "parallel-b"]
    );
}

#[test]
fn schedule_thread_node_stays_on_caller_and_overlaps_compatible_worker() {
    let schedule_thread = std::thread::current().id();
    let serial_thread = Arc::new(Mutex::new(None));
    let worker_thread = Arc::new(Mutex::new(None));
    let (started_sender, started_receiver) = sync_channel(1);
    let (release_sender, release_receiver) = sync_channel(1);
    let started_receiver = Arc::new(Mutex::new(started_receiver));
    let release_receiver = Arc::new(Mutex::new(release_receiver));

    let parallel = {
        let worker_thread = worker_thread.clone();
        let release_receiver = release_receiver.clone();
        move || {
            let current = std::thread::current().id();
            *worker_thread.lock().unwrap() = Some(current);
            started_sender.send(current).unwrap();
            release_receiver
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(2))
                .expect("serial node did not overlap the worker");
        }
    };
    let serial = {
        let serial_thread = serial_thread.clone();
        let started_receiver = started_receiver.clone();
        move || {
            *serial_thread.lock().unwrap() = Some(std::thread::current().id());
            started_receiver
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(2))
                .expect("parallel worker did not start");
            let _ = release_sender.send(());
        }
    };

    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system(Box::new(parallel.into_system()));
    executor.add_schedule_thread_system(Box::new(serial.into_system()));
    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(*serial_thread.lock().unwrap(), Some(schedule_thread));
    assert_ne!(*worker_thread.lock().unwrap(), Some(schedule_thread));
}

#[test]
fn explicitly_ordered_world_exclusive_observes_only_predecessor_commands() {
    fn spawn(mut commands: Commands) {
        commands.spawn_empty();
    }

    let observed = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system_to_set("before", Box::new(spawn.into_system()));
    {
        let observed = observed.clone();
        executor.add_exclusive_system_to_set(
            "barrier",
            Box::new(move |world| {
                observed.lock().unwrap().push(world.alive_count());
            }),
        );
    }
    executor.add_system_to_set("after", Box::new(spawn.into_system()));
    executor.configure_set_order("before", "barrier");
    executor.configure_set_order("barrier", "after");
    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(*observed.lock().unwrap(), vec![1]);
    assert_eq!(world.alive_count(), 2);
}

#[derive(Clone, Copy)]
enum TestRunMode {
    Parallel,
    Sequential,
    Profiled,
}

fn run_mixed_workload(mode: TestRunMode) -> (Vec<String>, u32, Vec<String>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    {
        let log = log.clone();
        executor.add_system_to_set(
            "worker-a",
            Box::new(
                (move |mut commands: Commands| {
                    log.lock().unwrap().push("parallel-a".to_string());
                    commands.spawn_empty();
                })
                .into_system(),
            ),
        );
    }
    {
        let log = log.clone();
        executor.add_schedule_thread_system_to_set(
            "schedule-thread",
            Box::new(
                (move |mut commands: Commands| {
                    log.lock().unwrap().push("serial".to_string());
                    commands.spawn_empty();
                })
                .into_system(),
            ),
        );
    }
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set(
            "exclusive-a",
            Box::new(move |world| {
                log.lock()
                    .unwrap()
                    .push(format!("exclusive:{}", world.alive_count()));
            }),
        );
    }
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set(
            "exclusive-b",
            Box::new(move |world| {
                world.spawn();
                log.lock()
                    .unwrap()
                    .push(format!("world:{}", world.alive_count()));
            }),
        );
    }
    {
        let log = log.clone();
        executor.add_system_to_set(
            "worker-b",
            Box::new(
                (move |mut commands: Commands| {
                    log.lock().unwrap().push("parallel-b".to_string());
                    commands.spawn_empty();
                })
                .into_system(),
            ),
        );
    }

    executor.configure_set_order("worker-a", "schedule-thread");
    executor.configure_set_order("schedule-thread", "worker-b");
    executor.configure_set_order("worker-b", "exclusive-a");
    executor.configure_set_order("exclusive-a", "exclusive-b");

    if matches!(mode, TestRunMode::Sequential) {
        executor.set_parallel(false);
    }
    executor.initialize(&mut world);
    let timings = if matches!(mode, TestRunMode::Profiled) {
        executor.run_profiled(&mut world)
    } else {
        executor.run(&mut world);
        Vec::new()
    };

    let entries = log.lock().unwrap().clone();
    let timing_names = timings.into_iter().map(|(name, _)| name).collect();
    (entries, world.alive_count(), timing_names)
}

#[test]
fn parallel_sequential_and_profiled_paths_have_identical_effects() {
    let parallel = run_mixed_workload(TestRunMode::Parallel);
    let sequential = run_mixed_workload(TestRunMode::Sequential);
    let profiled = run_mixed_workload(TestRunMode::Profiled);

    assert_eq!(parallel.0, sequential.0);
    assert_eq!(parallel.0, profiled.0);
    assert_eq!(parallel.1, 4);
    assert_eq!(parallel.1, sequential.1);
    assert_eq!(parallel.1, profiled.1);
    assert_eq!(profiled.2.len(), 5);
    assert_eq!(
        profiled
            .2
            .iter()
            .filter(|name| name.as_str() == "WorldExclusive")
            .count(),
        2
    );
}

#[test]
fn nested_single_worker_pool_uses_deadlock_free_sequential_path() {
    let runs = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    {
        let runs = runs.clone();
        executor.add_system(Box::new(
            (move || {
                runs.fetch_add(1, Ordering::SeqCst);
            })
            .into_system(),
        ));
    }
    executor.add_schedule_thread_system(Box::new((|| {}).into_system()));
    executor.initialize(&mut world);

    rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap()
        .install(|| executor.run(&mut world));

    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[test]
fn worker_panic_does_not_release_dependent_nodes() {
    let dependent_runs = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system_to_set(
        "panic",
        Box::new((|| panic!("worker failed")).into_system()),
    );
    {
        let dependent_runs = dependent_runs.clone();
        executor.add_system_to_set(
            "dependent",
            Box::new(
                (move || {
                    dependent_runs.fetch_add(1, Ordering::SeqCst);
                })
                .into_system(),
            ),
        );
    }
    executor.configure_set_order("panic", "dependent");
    executor.initialize(&mut world);

    let result = std::panic::catch_unwind(AssertUnwindSafe(|| executor.run(&mut world)));

    assert!(result.is_err());
    assert_eq!(dependent_runs.load(Ordering::SeqCst), 0);
}

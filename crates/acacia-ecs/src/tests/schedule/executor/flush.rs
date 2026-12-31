use acacia_benchmark_support::allocations_during;

use super::*;

/// A system whose flush reports applied commands a set number of times, and
/// notes each flush.
struct FlushingSystem {
    name: &'static str,
    busy_flushes: usize,
    log: Arc<Mutex<Vec<&'static str>>>,
    access: Access,
}

impl FlushingSystem {
    fn new(name: &'static str, busy_flushes: usize, log: &Arc<Mutex<Vec<&'static str>>>) -> Self {
        Self {
            name,
            busy_flushes,
            log: log.clone(),
            access: Access::new(),
        }
    }
}

impl System for FlushingSystem {
    fn name(&self) -> &str {
        self.name
    }

    fn access(&self) -> &Access {
        &self.access
    }

    fn run_shared(&mut self, _world: WorldAccess<'_>) {}

    fn initialize(&mut self, _world: &mut World) {}

    fn flush_commands(&mut self, _world: &mut World) -> bool {
        self.log.lock().unwrap().push(self.name);
        let busy = self.busy_flushes > 0;
        self.busy_flushes = self.busy_flushes.saturating_sub(1);
        busy
    }
}

fn sequential_executor(systems: Vec<FlushingSystem>) -> (PhaseExecutor, World) {
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.set_parallel(false);
    for system in systems {
        executor.add_system(Box::new(system));
    }
    executor.initialize(&mut world);
    (executor, world)
}

#[test]
fn only_systems_that_applied_commands_are_flushed_again() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let (mut executor, mut world) = sequential_executor(vec![
        FlushingSystem::new("twice", 2, &log),
        FlushingSystem::new("never", 0, &log),
        FlushingSystem::new("once", 1, &log),
    ]);

    executor.run(&mut world);

    assert_eq!(
        *log.lock().unwrap(),
        ["twice", "never", "once", "twice", "once", "twice"]
    );
}

#[test]
fn eighth_flush_round_without_commands_ends_the_flush() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let (mut executor, mut world) = sequential_executor(vec![FlushingSystem::new("seven", 7, &log)]);

    executor.run(&mut world);

    assert_eq!(log.lock().unwrap().len(), 8);
}

#[test]
fn eighth_flush_round_with_commands_panics() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let (mut executor, mut world) = sequential_executor(vec![FlushingSystem::new("eight", 8, &log)]);

    let result = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| executor.run(&mut world)));

    let payload = result.expect_err("a flush that never settles must panic");
    assert_eq!(
        payload.downcast_ref::<&str>(),
        Some(&"command flush exceeded 8 iterations -- possible infinite loop")
    );
    assert_eq!(log.lock().unwrap().len(), 8);
}

#[test]
fn run_of_systems_without_commands_allocates_nothing() {
    let runs = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.set_parallel(false);
    for _ in 0..3 {
        executor.add_system(Box::new(InitCountingSystem::new(
            Arc::new(AtomicUsize::new(0)),
            runs.clone(),
        )));
    }
    executor.add_exclusive_system(|_: &mut World| {});
    executor.initialize(&mut world);
    executor.run(&mut world);

    let (_, allocations) = allocations_during(|| executor.run(&mut world));

    assert_eq!(allocations, 0);
    assert_eq!(runs.load(Ordering::SeqCst), 6);
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
#[test]
fn schedule_thread_segment_without_commands_allocates_nothing() {
    let runs = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    for _ in 0..3 {
        executor.add_schedule_thread_system(Box::new(InitCountingSystem::new(
            Arc::new(AtomicUsize::new(0)),
            runs.clone(),
        )));
    }
    executor.initialize(&mut world);
    executor.run(&mut world);

    let (_, allocations) = allocations_during(|| executor.run(&mut world));

    assert_eq!(allocations, 0);
    assert_eq!(runs.load(Ordering::SeqCst), 6);
}

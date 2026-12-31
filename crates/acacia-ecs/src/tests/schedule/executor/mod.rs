use super::*;
use crate::command::Commands;
use crate::system::function_system::IntoSystem;
use crate::world_access::WorldAccess;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicUsize, Ordering};
#[cfg(feature = "parallel")]
use core::time::Duration;
use std::sync::Mutex;
#[cfg(feature = "parallel")]
use std::sync::mpsc::sync_channel;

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

    fn run_shared(&mut self, _world: WorldAccess<'_>) {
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

    fn run_shared(&mut self, _world: WorldAccess<'_>) {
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
fn initialize_rebuilds_the_graph_only_after_a_change() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system_to_set("first", Box::new(LoggingSystem::new("first", log.clone())));
    executor.add_system_to_set("second", Box::new(LoggingSystem::new("second", log.clone())));
    executor.configure_set_order("first", "second");
    executor.initialize(&mut world);
    // The first node's dependents list is a fresh allocation in every build. A
    // graph that is still held keeps its address from being used again.
    let graph_build = |executor: &PhaseExecutor| {
        let graph = executor.graph.as_ref().expect("initialized executor has a graph");
        graph.dependents(0).as_ptr()
    };
    let built = graph_build(&executor);

    executor.initialize(&mut world);
    assert_eq!(graph_build(&executor), built);

    executor.configure_set_order("first", "second");
    assert!(executor.graph.is_some());
    executor.initialize(&mut world);
    assert_eq!(graph_build(&executor), built);

    executor.add_system(Box::new(LoggingSystem::new("third", log)));
    assert!(executor.graph.is_none());
    executor.initialize(&mut world);
    assert_eq!(executor.graph.as_ref().map(SystemGraph::len), Some(3));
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

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
#[test]
fn parallel_runs_reuse_dependency_scratch_allocations() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system(Box::new(LoggingSystem::new("first", log.clone())));
    executor.add_system(Box::new(LoggingSystem::new("second", log)));
    executor.initialize(&mut world);

    executor.run(&mut world);
    let first_allocations = executor.parallel_scratch.get_mut().allocation_ptrs();
    executor.run(&mut world);
    let second_allocations = executor.parallel_scratch.get_mut().allocation_ptrs();

    assert_eq!(first_allocations, second_allocations);
}

#[cfg(all(feature = "parallel", feature = "profiler"))]
fn with_profiler_scope_enabled(f: impl FnOnce()) {
    static PROFILER_LOCK: Mutex<()> = Mutex::new(());

    struct Guard(bool);

    impl Drop for Guard {
        fn drop(&mut self) {
            acacia_profiler::scope::reset_thread_state();
            acacia_profiler::scope::set_enabled(self.0);
        }
    }

    let _lock = PROFILER_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _guard = Guard(acacia_profiler::scope::is_enabled());
    acacia_profiler::scope::reset_thread_state();
    acacia_profiler::scope::set_enabled(true);
    f();
}

#[cfg(feature = "std")]
mod dispatch;
#[cfg(feature = "std")]
mod execution;
#[cfg(feature = "std")]
mod flush;
#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
mod hand_off;
mod ordering;

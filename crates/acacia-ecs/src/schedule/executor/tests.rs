use super::*;
use crate::command::Commands;
use crate::system::function_system::IntoSystem;
use crate::world_cell::UnsafeWorldCell;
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

mod execution;
mod ordering;

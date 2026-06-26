use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::query::access::Access;
use crate::system::function_system::System;
use crate::world::World;
use crate::world_cell::{clear_debug_access, set_debug_access, UnsafeWorldCell};

use super::graph::SystemGraph;
use super::set::SystemSet;

type ExclusiveSystem = Box<dyn FnMut(&mut World) + Send>;

/// A wrapper around `UnsafeCell` that implements `Sync`.
///
/// # Safety
///
/// The dependency graph guarantees that each cell is accessed by exactly one
/// thread at a time, so no data races can occur.
struct SyncCell<T>(UnsafeCell<T>);

unsafe impl<T> Sync for SyncCell<T> {}
unsafe impl<T: Send> Send for SyncCell<T> {}

impl<T> SyncCell<T> {
    fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    fn get(&self) -> *mut T {
        self.0.get()
    }
}

struct SystemSetData {
    label: String,
    systems: Vec<SystemEntry>,
}

struct SystemEntry {
    system: Box<dyn System>,
    initialized: bool,
}

impl SystemEntry {
    fn new(system: Box<dyn System>) -> Self {
        Self {
            system,
            initialized: false,
        }
    }
}

struct FlatSystem {
    set_label: String,
    entry: SyncCell<SystemEntry>,
}

struct ExclusiveSystemEntry {
    set_label: String,
    system: ExclusiveSystem,
}

/// Executor for systems within a single phase.
///
/// When `parallel` is true (default), non-conflicting systems are dispatched
/// concurrently via rayon. When false, all systems run sequentially (useful
/// for debugging).
pub struct PhaseExecutor {
    sets: Vec<SystemSetData>,
    ordering_constraints: Vec<(String, String)>,
    exclusive_systems: Vec<ExclusiveSystemEntry>,
    /// Flattened system list built during `initialize()`, used for parallel dispatch.
    flat_systems: Vec<FlatSystem>,
    /// Dependency graph built from system access during `initialize()`.
    graph: Option<SystemGraph>,
    parallel_remaining: Vec<AtomicUsize>,
    parallel_scheduled: Vec<AtomicBool>,
    flush_indices: Vec<usize>,
    next_flush_indices: Vec<usize>,
    /// When true, use rayon-based parallel dispatch. When false, sequential.
    parallel: bool,
}

// SAFETY: Each UnsafeCell<Box<dyn System>> is accessed by exactly one thread
// at a time, guaranteed by the dependency graph. Systems themselves are
// Send + Sync.
unsafe impl Send for PhaseExecutor {}
unsafe impl Sync for PhaseExecutor {}

impl PhaseExecutor {
    pub fn new() -> Self {
        Self {
            sets: Vec::new(),
            ordering_constraints: Vec::new(),
            exclusive_systems: Vec::new(),
            flat_systems: Vec::new(),
            graph: None,
            parallel_remaining: Vec::new(),
            parallel_scheduled: Vec::new(),
            flush_indices: Vec::new(),
            next_flush_indices: Vec::new(),
            parallel: !cfg!(target_arch = "wasm32"),
        }
    }

    /// Set whether to use parallel execution. Default is true.
    pub fn set_parallel(&mut self, parallel: bool) {
        self.parallel = parallel;
    }

    /// Add an exclusive system that receives `&mut World` directly.
    pub fn add_exclusive_system(&mut self, system: ExclusiveSystem) {
        self.add_exclusive_system_to_set("", system);
    }

    /// Add an exclusive system to a named set.
    pub fn add_exclusive_system_to_set(&mut self, set_label: &str, system: ExclusiveSystem) {
        self.exclusive_systems.push(ExclusiveSystemEntry {
            set_label: set_label.to_string(),
            system,
        });
    }

    /// Add a system to the default (unnamed) set.
    pub fn add_system(&mut self, system: Box<dyn System>) {
        if let Some(set) = self.sets.iter_mut().find(|s| s.label.is_empty()) {
            set.systems.push(SystemEntry::new(system));
        } else {
            self.sets.push(SystemSetData {
                label: String::new(),
                systems: vec![SystemEntry::new(system)],
            });
        }
    }

    /// Add a system to a named set.
    pub fn add_system_to_set(&mut self, set_label: &str, system: Box<dyn System>) {
        if let Some(set) = self.sets.iter_mut().find(|s| s.label == set_label) {
            set.systems.push(SystemEntry::new(system));
        } else {
            self.sets.push(SystemSetData {
                label: set_label.to_string(),
                systems: vec![SystemEntry::new(system)],
            });
        }
    }

    fn restore_flat_systems_to_sets(&mut self) {
        if self.flat_systems.is_empty() {
            return;
        }

        let pending_sets = std::mem::take(&mut self.sets);
        let mut restored: Vec<SystemSetData> = Vec::new();
        for flat in self.flat_systems.drain(..) {
            let label = flat.set_label;
            let entry = flat.entry.0.into_inner();
            if let Some(set) = restored
                .iter_mut()
                .find(|existing_set| existing_set.label == label)
            {
                set.systems.push(entry);
            } else {
                restored.push(SystemSetData {
                    label,
                    systems: vec![entry],
                });
            }
        }

        for mut pending in pending_sets {
            if let Some(set) = restored.iter_mut().find(|set| set.label == pending.label) {
                set.systems.append(&mut pending.systems);
            } else {
                restored.push(pending);
            }
        }

        self.sets = restored;
    }

    /// Configure ordering: `before` must run before `after`.
    pub fn configure_set_order(&mut self, before: &str, after: &str) {
        self.ordering_constraints
            .push((before.to_string(), after.to_string()));
    }

    /// Add a system to a typed set.
    pub fn add_system_in_set<S: SystemSet>(&mut self, system: Box<dyn System>) {
        self.add_system_to_set(S::label(), system);
    }

    /// Configure ordering between two typed sets: `Before` runs before `After`.
    pub fn configure_set_order_typed<Before: SystemSet, After: SystemSet>(&mut self) {
        self.configure_set_order(Before::label(), After::label());
    }

    fn set_ordering_edges(&self, all_systems: &[(String, SystemEntry)]) -> Vec<(usize, usize)> {
        use std::collections::HashMap;

        let mut indices_by_label: HashMap<&str, Vec<usize>> = HashMap::new();
        for (idx, (label, _)) in all_systems.iter().enumerate() {
            indices_by_label
                .entry(label.as_str())
                .or_default()
                .push(idx);
        }

        let mut edges = Vec::new();
        for (before, after) in &self.ordering_constraints {
            if let (Some(from_indices), Some(to_indices)) = (
                indices_by_label.get(before.as_str()),
                indices_by_label.get(after.as_str()),
            ) {
                for &from in from_indices {
                    for &to in to_indices {
                        if from != to {
                            edges.push((from, to));
                        }
                    }
                }
            }
        }
        edges
    }

    /// Apply ordering constraints via topological sort (Kahn's algorithm).
    fn apply_ordering(&mut self) {
        if self.ordering_constraints.is_empty() {
            return;
        }

        use std::collections::{HashMap, VecDeque};

        let label_to_idx: HashMap<&str, usize> = self
            .sets
            .iter()
            .enumerate()
            .map(|(i, s)| (s.label.as_str(), i))
            .collect();

        let n = self.sets.len();
        let mut in_degree = vec![0u32; n];
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];

        for (before, after) in &self.ordering_constraints {
            if let (Some(&bi), Some(&ai)) = (
                label_to_idx.get(before.as_str()),
                label_to_idx.get(after.as_str()),
            ) {
                adj[bi].push(ai);
                in_degree[ai] += 1;
            }
        }

        let mut queue: VecDeque<usize> = VecDeque::new();
        for (i, deg) in in_degree.iter().enumerate() {
            if *deg == 0 {
                queue.push_back(i);
            }
        }

        let mut order: Vec<usize> = Vec::with_capacity(n);
        while let Some(idx) = queue.pop_front() {
            order.push(idx);
            for &neighbor in &adj[idx] {
                in_degree[neighbor] -= 1;
                if in_degree[neighbor] == 0 {
                    queue.push_back(neighbor);
                }
            }
        }

        assert_eq!(
            order.len(),
            n,
            "cycle detected in system set ordering constraints"
        );

        let mut sorted_sets: Vec<Option<SystemSetData>> = self.sets.drain(..).map(Some).collect();
        for idx in order {
            self.sets.push(
                sorted_sets[idx]
                    .take()
                    .expect("topo-sort guarantees each set is present"),
            );
        }
    }

    fn apply_exclusive_ordering(&mut self) {
        if self.ordering_constraints.is_empty() || self.exclusive_systems.len() < 2 {
            return;
        }

        use std::collections::{HashMap, VecDeque};

        let mut labels: Vec<String> = Vec::new();
        for entry in &self.exclusive_systems {
            if !labels.iter().any(|label| label == &entry.set_label) {
                labels.push(entry.set_label.clone());
            }
        }

        let label_to_idx: HashMap<String, usize> = labels
            .iter()
            .cloned()
            .enumerate()
            .map(|(idx, label)| (label, idx))
            .collect();

        let n = labels.len();
        let mut in_degree = vec![0u32; n];
        let mut adj: Vec<Vec<usize>> = (0..n).map(|_| Vec::new()).collect();

        for (before, after) in &self.ordering_constraints {
            let (Some(&bi), Some(&ai)) = (label_to_idx.get(before), label_to_idx.get(after)) else {
                continue;
            };
            if bi == ai || adj[bi].contains(&ai) {
                continue;
            }
            adj[bi].push(ai);
            in_degree[ai] += 1;
        }

        let mut queue: VecDeque<usize> = VecDeque::new();
        for (i, deg) in in_degree.iter().enumerate() {
            if *deg == 0 {
                queue.push_back(i);
            }
        }

        let mut order: Vec<usize> = Vec::with_capacity(n);
        while let Some(idx) = queue.pop_front() {
            order.push(idx);
            for &neighbor in &adj[idx] {
                in_degree[neighbor] -= 1;
                if in_degree[neighbor] == 0 {
                    queue.push_back(neighbor);
                }
            }
        }

        assert_eq!(
            order.len(),
            n,
            "cycle detected in exclusive system set ordering constraints"
        );

        let mut grouped: Vec<Vec<ExclusiveSystemEntry>> = (0..n).map(|_| Vec::new()).collect();
        for entry in self.exclusive_systems.drain(..) {
            let idx = *label_to_idx
                .get(&entry.set_label)
                .expect("label map was built from exclusive systems");
            grouped[idx].push(entry);
        }

        self.exclusive_systems = Vec::new();
        for idx in order {
            self.exclusive_systems.append(&mut grouped[idx]);
        }
    }

    /// Initialize all systems and build the dependency graph.
    pub fn initialize(&mut self, world: &mut World) {
        self.restore_flat_systems_to_sets();
        self.apply_ordering();
        self.apply_exclusive_ordering();

        for set in &mut self.sets {
            for entry in &mut set.systems {
                if !entry.initialized {
                    entry.system.initialize(world);
                    entry.initialized = true;
                }
            }
        }

        // Flatten all systems and build the dependency graph.
        let mut all_systems: Vec<(String, SystemEntry)> = Vec::new();
        for set in &mut self.sets {
            let label = set.label.clone();
            all_systems.extend(set.systems.drain(..).map(|entry| (label.clone(), entry)));
        }
        self.sets.clear();

        let graph = {
            let accesses: Vec<&Access> = all_systems
                .iter()
                .map(|(_, entry)| entry.system.access())
                .collect();
            let exclusive_flags = vec![false; all_systems.len()];
            let ordering_edges = self.set_ordering_edges(&all_systems);
            SystemGraph::build_with_extra_edges(&accesses, &exclusive_flags, &ordering_edges)
        };

        self.graph = Some(graph);
        self.flat_systems = all_systems
            .into_iter()
            .map(|(set_label, entry)| FlatSystem {
                set_label,
                entry: SyncCell::new(entry),
            })
            .collect();
        let system_count = self.flat_systems.len();
        self.parallel_remaining.clear();
        self.parallel_scheduled.clear();
        self.parallel_remaining
            .extend((0..system_count).map(|_| AtomicUsize::new(0)));
        self.parallel_scheduled
            .extend((0..system_count).map(|_| AtomicBool::new(false)));
        self.flush_indices.clear();
        self.next_flush_indices.clear();
    }

    /// Run all systems, then flush all command queues.
    pub fn run(&mut self, world: &mut World) {
        if self.graph.is_some() && self.parallel {
            self.run_parallel(world);
        } else {
            self.run_sequential(world);
        }

        self.flush_commands(world);

        for entry in &mut self.exclusive_systems {
            (entry.system)(world);
        }
    }

    /// Run all systems with per-system timing. Returns (name, duration_us) pairs.
    pub fn run_profiled(&mut self, world: &mut World) -> Vec<(String, f64)> {
        let timings = self.run_sequential_profiled(world);

        self.flush_commands(world);

        for entry in &mut self.exclusive_systems {
            (entry.system)(world);
        }

        timings
    }

    /// Sequential execution with per-system timing collection.
    fn run_sequential_profiled(&mut self, world: &mut World) -> Vec<(String, f64)> {
        let mut timings = Vec::new();
        if !self.flat_systems.is_empty() {
            for cell in &self.flat_systems {
                let entry = unsafe { &mut *cell.entry.get() };
                let system = &mut entry.system;
                let name = system.name().to_string();
                set_debug_access(system.access());
                let start = std::time::Instant::now();
                system.run(world);
                let elapsed_us = start.elapsed().as_secs_f64() * 1_000_000.0;
                clear_debug_access();
                for cid in system.consumer_ids() {
                    world.clear_change_bits_for_consumer(cid);
                }
                timings.push((name, elapsed_us));
            }
        } else {
            for set in &mut self.sets {
                for entry in &mut set.systems {
                    let system = &mut entry.system;
                    let name = system.name().to_string();
                    set_debug_access(system.access());
                    let start = std::time::Instant::now();
                    system.run(world);
                    let elapsed_us = start.elapsed().as_secs_f64() * 1_000_000.0;
                    clear_debug_access();
                    for cid in system.consumer_ids() {
                        world.clear_change_bits_for_consumer(cid);
                    }
                    timings.push((name, elapsed_us));
                }
            }
        }
        timings
    }

    /// Sequential execution path (fallback or when no graph is built).
    fn run_sequential(&mut self, world: &mut World) {
        if !self.flat_systems.is_empty() {
            for cell in &self.flat_systems {
                let entry = unsafe { &mut *cell.entry.get() };
                let system = &mut entry.system;
                set_debug_access(system.access());
                system.run(world);
                clear_debug_access();
                // Clear this system's per-consumer change bits.
                for cid in system.consumer_ids() {
                    world.clear_change_bits_for_consumer(cid);
                }
            }
        } else {
            for set in &mut self.sets {
                for entry in &mut set.systems {
                    let system = &mut entry.system;
                    set_debug_access(system.access());
                    system.run(world);
                    clear_debug_access();
                    for cid in system.consumer_ids() {
                        world.clear_change_bits_for_consumer(cid);
                    }
                }
            }
        }
    }

    /// Parallel execution using rayon and the dependency graph.
    fn run_parallel(&mut self, world: &mut World) {
        let graph = self.graph.as_ref().unwrap();
        let n = graph.len();
        if n == 0 {
            return;
        }

        if self.parallel_remaining.len() != n {
            self.parallel_remaining.clear();
            self.parallel_remaining
                .extend((0..n).map(|_| AtomicUsize::new(0)));
        }
        if self.parallel_scheduled.len() != n {
            self.parallel_scheduled.clear();
            self.parallel_scheduled
                .extend((0..n).map(|_| AtomicBool::new(false)));
        }
        for i in 0..n {
            self.parallel_remaining[i].store(graph.in_degree(i), Ordering::Release);
            self.parallel_scheduled[i].store(false, Ordering::Release);
        }
        let completed = AtomicUsize::new(0);

        let context = ParallelRunContext {
            systems: &self.flat_systems,
            cell: unsafe { UnsafeWorldCell::new(world) },
            graph,
            remaining: &self.parallel_remaining,
            scheduled: &self.parallel_scheduled,
            completed: &completed,
        };

        rayon::scope(|scope| {
            for i in 0..n {
                if self.parallel_remaining[i].load(Ordering::Acquire) == 0
                    && !self.parallel_scheduled[i].swap(true, Ordering::AcqRel)
                {
                    spawn_system(scope, i, &context);
                }
            }
        });

        assert_eq!(
            completed.load(Ordering::Acquire),
            n,
            "cycle detected in system dependency graph"
        );
    }

    /// Flush command queues from all systems, looping until no more work.
    fn flush_commands(&mut self, world: &mut World) {
        self.flush_indices.clear();
        self.flush_indices.extend(0..self.flat_systems.len());

        for iteration in 0..8 {
            let mut any_flushed = false;
            self.next_flush_indices.clear();
            for &index in &self.flush_indices {
                let cell = &self.flat_systems[index];
                let entry = unsafe { &mut *cell.entry.get() };
                let system = &mut entry.system;
                if system.flush_commands(world) {
                    any_flushed = true;
                    self.next_flush_indices.push(index);
                }
            }
            if !any_flushed {
                break;
            }
            std::mem::swap(&mut self.flush_indices, &mut self.next_flush_indices);
            if iteration == 7 {
                panic!("command flush exceeded 8 iterations -- possible infinite loop");
            }
        }
    }
}

struct ParallelRunContext<'scope> {
    systems: &'scope [FlatSystem],
    cell: UnsafeWorldCell<'scope>,
    graph: &'scope SystemGraph,
    remaining: &'scope [AtomicUsize],
    scheduled: &'scope [AtomicBool],
    completed: &'scope AtomicUsize,
}

/// Spawn a single system on the rayon scope, and when it completes,
/// decrement dependents' counters and spawn any that become ready.
fn spawn_system<'scope>(
    scope: &rayon::Scope<'scope>,
    index: usize,
    context: &'scope ParallelRunContext<'scope>,
) {
    scope.spawn(move |scope| {
        // SAFETY: Each system is accessed by exactly one thread at a time.
        // The dependency graph guarantees that conflicting systems never run
        // concurrently.
        let entry = unsafe { &mut *context.systems[index].entry.get() };
        let system = &mut entry.system;
        set_debug_access(system.access());
        // SAFETY: The scheduler guarantees non-aliasing via the dependency graph.
        unsafe { system.run_unsafe(context.cell) };
        clear_debug_access();

        // Clear this system's per-consumer change bits.
        // SAFETY: clear_change_bits_for_consumer only touches atomic bitvec words
        // for this specific consumer, which no other system accesses concurrently.
        for cid in system.consumer_ids() {
            unsafe { context.cell.clear_change_bits_for_consumer(cid) };
        }
        context.completed.fetch_add(1, Ordering::AcqRel);

        // Notify dependents.
        for &dep in context.graph.dependents(index) {
            let prev = context.remaining[dep].fetch_sub(1, Ordering::AcqRel);
            if prev == 1 && !context.scheduled[dep].swap(true, Ordering::AcqRel) {
                spawn_system(scope, dep, context);
            }
        }
    });
}

impl Default for PhaseExecutor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    };

    struct InitCountingSystem {
        initializes: Arc<AtomicUsize>,
        runs: Arc<AtomicUsize>,
        access: Access,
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

        executor.add_system(Box::new(InitCountingSystem::new(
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

        let make_entry = || {
            SystemEntry::new(Box::new(InitCountingSystem::new(
                Arc::new(AtomicUsize::new(0)),
                Arc::new(AtomicUsize::new(0)),
            )))
        };
        let systems = vec![
            ("A".to_string(), make_entry()),
            ("A".to_string(), make_entry()),
            ("B".to_string(), make_entry()),
            ("C".to_string(), make_entry()),
            ("B".to_string(), make_entry()),
        ];

        let edges = executor.set_ordering_edges(&systems);

        assert_eq!(edges, vec![(0, 2), (0, 4), (1, 2), (1, 4), (2, 3), (4, 3)]);
    }

    #[test]
    fn exclusive_systems_honor_set_ordering() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut world = World::new();
        let mut executor = PhaseExecutor::new();

        {
            let log = log.clone();
            executor
                .add_exclusive_system_to_set("C", Box::new(move |_| log.lock().unwrap().push("C")));
        }
        {
            let log = log.clone();
            executor
                .add_exclusive_system_to_set("B", Box::new(move |_| log.lock().unwrap().push("B")));
        }
        {
            let log = log.clone();
            executor
                .add_exclusive_system_to_set("A", Box::new(move |_| log.lock().unwrap().push("A")));
        }

        executor.configure_set_order("A", "B");
        executor.configure_set_order("B", "C");
        executor.initialize(&mut world);
        executor.run(&mut world);

        assert_eq!(*log.lock().unwrap(), vec!["A", "B", "C"]);
    }
}

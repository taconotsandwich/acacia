pub mod executor;
pub mod graph;
pub mod phase;
pub mod set;

pub use executor::PhaseExecutor;
pub use phase::Phase;
pub use set::{IntoSystemConfig, SystemConfig, SystemSet};

use std::any::TypeId;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::resource::Resource;
use crate::system::function_system::IntoSystem;
use crate::world::World;

// ---------------------------------------------------------------------------
// Fixed timestep configuration (read by the scheduler)
// ---------------------------------------------------------------------------

/// Resource that drives the FixedUpdate multi-iteration loop.
///
/// Insert this into the `World` before the first frame. The scheduler reads
/// `delta_secs` (the variable frame delta written each frame by the `Time`
/// resource or equivalent) and runs the FixedUpdate phase 0..N times based on
/// the accumulated time.
pub struct FixedTimestep {
    /// Duration of one fixed step in seconds (default: 1/50 = 0.02).
    pub fixed_delta_secs: f32,
    /// Maximum number of FixedUpdate iterations per frame to prevent the
    /// "spiral of death" when the game falls behind real time.
    pub max_iterations: u32,
    /// Accumulated leftover time from previous frames. The scheduler manages
    /// this; callers should not modify it directly.
    pub accumulator: f32,
    /// The variable-rate frame delta to consume this frame. Must be written
    /// before `Schedule::run_once` is called (typically by `Time::update`).
    pub delta_secs: f32,
    /// Set to `true` by the scheduler while FixedUpdate systems are running.
    /// Systems can read this to know they are inside a fixed-rate iteration.
    pub in_fixed_update: bool,
}

impl FixedTimestep {
    pub fn new() -> Self {
        Self {
            fixed_delta_secs: 1.0 / 50.0,
            max_iterations: 8,
            accumulator: 0.0,
            delta_secs: 0.0,
            in_fixed_update: false,
        }
    }

    /// Create with a custom fixed delta (in seconds).
    pub fn with_fixed_delta(fixed_delta_secs: f32) -> Self {
        Self {
            fixed_delta_secs,
            ..Self::new()
        }
    }
}

impl Default for FixedTimestep {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for FixedTimestep {}

// ---------------------------------------------------------------------------
// Frame timing data (profiler integration)
// ---------------------------------------------------------------------------

/// Timing for a single system within a phase.
#[derive(Debug, Clone)]
pub struct SystemTimingEntry {
    pub name: String,
    pub phase: String,
    pub duration_us: f64,
}

/// Raw timing data collected during a single frame.
#[derive(Debug, Clone)]
pub struct FrameTimingData {
    /// Total frame time in microseconds.
    pub total_us: f64,
    /// Per-phase durations in microseconds, indexed by phase order
    /// (EarlyUpdate=0 .. PostRender=6).
    pub phase_us: [f64; 7],
    /// Per-system timing entries collected during this frame.
    pub system_timings: Vec<SystemTimingEntry>,
}

thread_local! {
    static PROFILING_ENABLED: RefCell<bool> = const { RefCell::new(false) };
    static FRAME_TIMINGS: RefCell<Option<FrameTimingData>> = const { RefCell::new(None) };
}

/// Enable or disable per-frame timing collection in the scheduler.
pub fn enable_profiling(enabled: bool) {
    PROFILING_ENABLED.with(|f| *f.borrow_mut() = enabled);
}

/// Take the most recent frame's timing data, if any. Clears the stored value.
pub fn take_frame_timings() -> Option<FrameTimingData> {
    FRAME_TIMINGS.with(|ft| ft.borrow_mut().take())
}

/// The complete schedule: a phase-keyed collection of executors.
pub struct Schedule {
    phases: HashMap<Phase, PhaseExecutor>,
    markers: HashSet<TypeId>,
    initialized: bool,
}

impl Schedule {
    pub fn new() -> Self {
        Self {
            phases: HashMap::new(),
            markers: HashSet::new(),
            initialized: false,
        }
    }

    /// Insert a schedule-local marker. Returns true when the marker was not
    /// already present.
    pub fn insert_marker<M: 'static>(&mut self) -> bool {
        self.markers.insert(TypeId::of::<M>())
    }

    /// Add a system to the given phase (default set).
    pub fn add_system<Params>(
        &mut self,
        phase: Phase,
        system: impl IntoSystem<Params, System: 'static>,
    ) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.add_system(Box::new(system.into_system()));
        self.initialized = false;
        self
    }

    /// Add a system to a named set within a phase.
    pub fn add_system_to_set<Params>(
        &mut self,
        phase: Phase,
        set: &str,
        system: impl IntoSystem<Params, System: 'static>,
    ) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.add_system_to_set(set, Box::new(system.into_system()));
        self.initialized = false;
        self
    }

    /// Add an exclusive system to the given phase. Exclusive systems receive
    /// `&mut World` directly and run after all command flushes.
    pub fn add_exclusive_system(
        &mut self,
        phase: Phase,
        system: impl FnMut(&mut World) + Send + 'static,
    ) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.add_exclusive_system(Box::new(system));
        self.initialized = false;
        self
    }

    /// Add an exclusive system to a named set within a phase. Exclusive
    /// systems receive `&mut World` directly, run after command flushes, and
    /// honor `configure_set_order` relative to other exclusive systems in the
    /// same phase.
    pub fn add_exclusive_system_to_set(
        &mut self,
        phase: Phase,
        set: &str,
        system: impl FnMut(&mut World) + Send + 'static,
    ) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.add_exclusive_system_to_set(set, Box::new(system));
        self.initialized = false;
        self
    }

    /// Configure set ordering within a phase.
    pub fn configure_set_order(&mut self, phase: Phase, before: &str, after: &str) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.configure_set_order(before, after);
        self.initialized = false;
        self
    }

    /// Add a system to a typed set within a phase.
    pub fn add_system_in_set<S: SystemSet, Params>(
        &mut self,
        phase: Phase,
        system: impl IntoSystem<Params, System: 'static>,
    ) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.add_system_in_set::<S>(Box::new(system.into_system()));
        self.initialized = false;
        self
    }

    /// Add a pre-configured system (produced by `.in_set()`) to a phase.
    pub fn add_system_config(&mut self, phase: Phase, config: SystemConfig) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.add_system_to_set(config.set_label, config.system);
        self.initialized = false;
        self
    }

    /// Configure ordering between typed sets within a phase.
    pub fn configure_set_order_typed<Before: SystemSet, After: SystemSet>(
        &mut self,
        phase: Phase,
    ) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.configure_set_order_typed::<Before, After>();
        self.initialized = false;
        self
    }

    /// Initialize all systems in all phases.
    pub fn initialize(&mut self, world: &mut World) {
        for phase in Phase::all_in_order() {
            if let Some(executor) = self.phases.get_mut(phase) {
                executor.initialize(world);
            }
        }
        self.initialized = true;
    }

    /// Run one complete frame: swap events, then execute all phases in order.
    ///
    /// When a [`FixedTimestep`] resource is present in the world, the
    /// `FixedUpdate` phase runs 0..N times based on accumulated delta time
    /// (with command flushes between iterations). All other phases run exactly
    /// once.
    ///
    /// When profiling is enabled via [`enable_profiling`], phase durations are
    /// recorded and can be retrieved with [`take_frame_timings`].
    pub fn run_once(&mut self, world: &mut World) {
        if !self.initialized {
            self.initialize(world);
        }

        world.swap_events();

        let profiling = PROFILING_ENABLED.with(|f| *f.borrow());

        // Read the per-frame delta once so we can tick delayed destroys.
        let frame_delta = world
            .get_resource::<FixedTimestep>()
            .map(|fs| fs.delta_secs)
            .unwrap_or(0.0);

        if profiling {
            let frame_start = std::time::Instant::now();
            let mut timings = [0.0f64; 7];
            let mut system_timings = Vec::new();

            for (i, phase) in Phase::all_in_order().iter().enumerate() {
                if *phase == Phase::Update {
                    world.tick_delayed_destroys(frame_delta);
                }
                let phase_name = phase.as_str();
                if *phase == Phase::FixedUpdate {
                    let start = std::time::Instant::now();
                    self.run_fixed_update(world);
                    timings[i] = start.elapsed().as_secs_f64() * 1_000_000.0;
                } else if let Some(executor) = self.phases.get_mut(phase) {
                    let start = std::time::Instant::now();
                    let per_system = executor.run_profiled(world);
                    timings[i] = start.elapsed().as_secs_f64() * 1_000_000.0;
                    for (name, dur) in per_system {
                        system_timings.push(SystemTimingEntry {
                            name,
                            phase: phase_name.to_string(),
                            duration_us: dur,
                        });
                    }
                }
            }

            let total_us = frame_start.elapsed().as_secs_f64() * 1_000_000.0;
            FRAME_TIMINGS.with(|ft| {
                *ft.borrow_mut() = Some(FrameTimingData {
                    total_us,
                    phase_us: timings,
                    system_timings,
                });
            });
        } else {
            for phase in Phase::all_in_order() {
                if *phase == Phase::Update {
                    world.tick_delayed_destroys(frame_delta);
                }
                if *phase == Phase::FixedUpdate {
                    self.run_fixed_update(world);
                } else if let Some(executor) = self.phases.get_mut(phase) {
                    executor.run(world);
                }
            }
        }
    }

    /// Run the FixedUpdate phase 0..N times based on the [`FixedTimestep`]
    /// accumulator. Falls back to a single run if no `FixedTimestep` resource
    /// is present.
    fn run_fixed_update(&mut self, world: &mut World) {
        let executor = match self.phases.get_mut(&Phase::FixedUpdate) {
            Some(e) => e as *mut PhaseExecutor,
            None => return,
        };

        // Read timestep parameters from the resource.
        let (fixed_dt, max_iter) = if let Some(fs) = world.get_resource::<FixedTimestep>() {
            (fs.fixed_delta_secs, fs.max_iterations)
        } else {
            // No FixedTimestep resource -- run once (legacy behavior).
            // SAFETY: executor pointer is valid; we hold &mut self.
            unsafe { &mut *executor }.run(world);
            return;
        };

        // Feed the frame's variable delta into the accumulator.
        let frame_delta = world.resource::<FixedTimestep>().delta_secs;
        world.resource_mut::<FixedTimestep>().accumulator += frame_delta;

        let mut iterations = 0u32;
        while world.resource::<FixedTimestep>().accumulator >= fixed_dt && iterations < max_iter {
            world.resource_mut::<FixedTimestep>().in_fixed_update = true;

            // SAFETY: executor pointer is valid; we hold &mut self and the
            // borrow to the FixedTimestep resource is not active here.
            unsafe { &mut *executor }.run(world);

            world.resource_mut::<FixedTimestep>().accumulator -= fixed_dt;
            iterations += 1;
        }

        world.resource_mut::<FixedTimestep>().in_fixed_update = false;

        // Clamp accumulator to avoid unbounded growth if max_iter was hit.
        if world.resource::<FixedTimestep>().accumulator > fixed_dt {
            world.resource_mut::<FixedTimestep>().accumulator = fixed_dt;
        }
    }
}

impl Default for Schedule {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Commands;
    use crate::component::{Health, Position};
    use crate::resource::Resource;
    use crate::system::param::{Res, ResMut};

    struct Counter {
        value: u32,
    }
    impl Resource for Counter {}

    struct Log {
        entries: Vec<String>,
    }
    impl Resource for Log {}

    #[test]
    fn single_system_runs() {
        fn increment(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }

        let mut world = World::new();
        world.insert_resource(Counter { value: 0 });

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::Update, increment);
        schedule.run_once(&mut world);

        assert_eq!(world.resource::<Counter>().value, 1);
    }

    #[test]
    fn multiple_systems_same_phase() {
        fn add_one(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }
        fn add_ten(mut counter: ResMut<Counter>) {
            counter.value += 10;
        }

        let mut world = World::new();
        world.insert_resource(Counter { value: 0 });

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::Update, add_one);
        schedule.add_system(Phase::Update, add_ten);
        schedule.run_once(&mut world);

        assert_eq!(world.resource::<Counter>().value, 11);
    }

    #[test]
    fn systems_in_different_phases_run_in_order() {
        fn early(mut log: ResMut<Log>) {
            log.entries.push("early".to_string());
        }
        fn update(mut log: ResMut<Log>) {
            log.entries.push("update".to_string());
        }
        fn late(mut log: ResMut<Log>) {
            log.entries.push("late".to_string());
        }

        let mut world = World::new();
        world.insert_resource(Log {
            entries: Vec::new(),
        });

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::LateUpdate, late);
        schedule.add_system(Phase::EarlyUpdate, early);
        schedule.add_system(Phase::Update, update);
        schedule.run_once(&mut world);

        let log = world.resource::<Log>();
        assert_eq!(log.entries, vec!["early", "update", "late"]);
    }

    #[test]
    fn commands_flush_after_phase() {
        fn spawn_entity(mut cmds: Commands) {
            cmds.spawn_empty();
        }

        let mut world = World::new();
        let mut schedule = Schedule::new();
        schedule.add_system(Phase::Update, spawn_entity);
        schedule.run_once(&mut world);

        assert_eq!(world.alive_count(), 1);
    }

    #[test]
    fn commands_only_spawners_are_serialized_by_allocator_access() {
        fn spawn_a(mut cmds: Commands) {
            for _ in 0..128 {
                cmds.spawn_empty();
            }
        }
        fn spawn_b(mut cmds: Commands) {
            for _ in 0..128 {
                cmds.spawn_empty();
            }
        }

        let mut world = World::new();
        let mut schedule = Schedule::new();
        schedule.add_system(Phase::Update, spawn_a);
        schedule.add_system(Phase::Update, spawn_b);

        schedule.run_once(&mut world);

        assert_eq!(world.alive_count(), 256);
    }

    #[test]
    fn schedule_run_once_full_frame() {
        fn sys(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }

        let mut world = World::new();
        world.insert_resource(Counter { value: 0 });

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::Update, sys);

        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Counter>().value, 1);

        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Counter>().value, 2);
    }

    #[test]
    fn system_with_commands_insert() {
        fn spawn_with_health(mut cmds: Commands) {
            let e = cmds.spawn_empty();
            cmds.insert(e, Health { hp: 42 });
        }

        let mut world = World::new();
        let mut schedule = Schedule::new();
        schedule.add_system(Phase::Update, spawn_with_health);
        schedule.run_once(&mut world);

        assert_eq!(world.alive_count(), 1);
        let mut found = false;
        world.query_each::<&Health, ()>(|h| {
            assert_eq!(h.hp, 42);
            found = true;
        });
        assert!(found);
    }

    #[test]
    fn event_swap_at_frame_start() {
        use crate::event::Event;

        struct MyEvent(u32);
        impl Event for MyEvent {}

        fn send_event_system(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }

        let mut world = World::new();
        world.insert_resource(Counter { value: 0 });
        world.register_event::<MyEvent>();
        world.send_event(MyEvent(42));

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::Update, send_event_system);

        schedule.run_once(&mut world);
        let events = world.read_events::<MyEvent>().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, 42);
    }

    #[test]
    fn three_set_ordering() {
        fn sys_a(mut log: ResMut<Log>) {
            log.entries.push("A".to_string());
        }
        fn sys_b(mut log: ResMut<Log>) {
            log.entries.push("B".to_string());
        }
        fn sys_c(mut log: ResMut<Log>) {
            log.entries.push("C".to_string());
        }

        let mut world = World::new();
        world.insert_resource(Log {
            entries: Vec::new(),
        });

        let mut schedule = Schedule::new();
        schedule.add_system_to_set(Phase::Update, "C", sys_c);
        schedule.add_system_to_set(Phase::Update, "A", sys_a);
        schedule.add_system_to_set(Phase::Update, "B", sys_b);
        schedule.configure_set_order(Phase::Update, "A", "B");
        schedule.configure_set_order(Phase::Update, "B", "C");
        schedule.run_once(&mut world);

        let log = world.resource::<Log>();
        assert_eq!(log.entries, vec!["A", "B", "C"]);
    }

    #[test]
    fn add_system_after_run_once_works() {
        fn add_one(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }
        fn add_ten(mut counter: ResMut<Counter>) {
            counter.value += 10;
        }

        let mut world = World::new();
        world.insert_resource(Counter { value: 0 });

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::Update, add_one);
        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Counter>().value, 1);

        schedule.add_system(Phase::Update, add_ten);
        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Counter>().value, 12);
    }

    #[test]
    fn adding_new_set_after_run_once_preserves_existing_set_order() {
        fn sys_a(mut log: ResMut<Log>) {
            log.entries.push("A".to_string());
        }
        fn sys_b(mut log: ResMut<Log>) {
            log.entries.push("B".to_string());
        }
        fn sys_c(mut log: ResMut<Log>) {
            log.entries.push("C".to_string());
        }

        let mut world = World::new();
        world.insert_resource(Log {
            entries: Vec::new(),
        });

        let mut schedule = Schedule::new();
        schedule.add_system_to_set(Phase::Update, "A", sys_a);
        schedule.add_system_to_set(Phase::Update, "B", sys_b);
        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Log>().entries, vec!["A", "B"]);

        world.resource_mut::<Log>().entries.clear();
        schedule.add_system_to_set(Phase::Update, "C", sys_c);
        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Log>().entries, vec!["A", "B", "C"]);
    }

    #[test]
    fn configure_set_order_after_run_once_rebuilds_schedule() {
        fn sys_a(mut log: ResMut<Log>) {
            log.entries.push("A".to_string());
        }
        fn sys_b(mut log: ResMut<Log>) {
            log.entries.push("B".to_string());
        }

        let mut world = World::new();
        world.insert_resource(Log {
            entries: Vec::new(),
        });

        let mut schedule = Schedule::new();
        schedule.add_system_to_set(Phase::Update, "B", sys_b);
        schedule.add_system_to_set(Phase::Update, "A", sys_a);
        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Log>().entries, vec!["B", "A"]);

        world.resource_mut::<Log>().entries.clear();
        schedule.configure_set_order(Phase::Update, "A", "B");
        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Log>().entries, vec!["A", "B"]);
    }

    #[test]
    fn set_ordering_is_enforced_for_disjoint_parallel_systems() {
        fn log() -> &'static std::sync::Mutex<Vec<&'static str>> {
            static LOG: std::sync::OnceLock<std::sync::Mutex<Vec<&'static str>>> =
                std::sync::OnceLock::new();
            LOG.get_or_init(|| std::sync::Mutex::new(Vec::new()))
        }

        fn sys_a() {
            std::thread::sleep(std::time::Duration::from_millis(20));
            log().lock().expect("log lock poisoned").push("A");
        }
        fn sys_b() {
            log().lock().expect("log lock poisoned").push("B");
        }

        log().lock().expect("log lock poisoned").clear();

        let mut world = World::new();
        let mut schedule = Schedule::new();
        schedule.add_system_to_set(Phase::Update, "A", sys_a);
        schedule.add_system_to_set(Phase::Update, "B", sys_b);
        schedule.configure_set_order(Phase::Update, "A", "B");
        schedule.run_once(&mut world);

        let entries = log().lock().expect("log lock poisoned").clone();
        assert_eq!(entries, vec!["A", "B"]);
    }

    #[test]
    fn default_set_ordering_participates_in_set_toposort() {
        fn sys_default(mut log: ResMut<Log>) {
            log.entries.push("default".to_string());
        }
        fn sys_named(mut log: ResMut<Log>) {
            log.entries.push("named".to_string());
        }

        let mut world = World::new();
        world.insert_resource(Log {
            entries: Vec::new(),
        });

        let mut schedule = Schedule::new();
        schedule.add_system_to_set(Phase::Update, "Named", sys_named);
        schedule.add_system(Phase::Update, sys_default);
        schedule.configure_set_order(Phase::Update, "", "Named");
        schedule.run_once(&mut world);

        assert_eq!(world.resource::<Log>().entries, vec!["default", "named"]);
    }

    #[allow(dead_code)]
    fn _assert_res_used(_r: Res<Counter>) {}
    #[allow(dead_code)]
    fn _assert_position_used(_p: &Position) {}

    // -- Typed SystemSet tests ------------------------------------------------

    struct SetA;
    impl SystemSet for SetA {
        fn label() -> &'static str {
            "SetA"
        }
    }

    struct SetB;
    impl SystemSet for SetB {
        fn label() -> &'static str {
            "SetB"
        }
    }

    struct SetC;
    impl SystemSet for SetC {
        fn label() -> &'static str {
            "SetC"
        }
    }

    #[test]
    fn typed_set_add_system_in_set() {
        fn sys_a(mut log: ResMut<Log>) {
            log.entries.push("A".to_string());
        }
        fn sys_b(mut log: ResMut<Log>) {
            log.entries.push("B".to_string());
        }

        let mut world = World::new();
        world.insert_resource(Log {
            entries: Vec::new(),
        });

        let mut schedule = Schedule::new();
        schedule.add_system_in_set::<SetB, _>(Phase::Update, sys_b);
        schedule.add_system_in_set::<SetA, _>(Phase::Update, sys_a);
        schedule.configure_set_order_typed::<SetA, SetB>(Phase::Update);
        schedule.run_once(&mut world);

        let log = world.resource::<Log>();
        assert_eq!(log.entries, vec!["A", "B"]);
    }

    #[test]
    fn typed_set_three_set_ordering() {
        fn sys_a(mut log: ResMut<Log>) {
            log.entries.push("A".to_string());
        }
        fn sys_b(mut log: ResMut<Log>) {
            log.entries.push("B".to_string());
        }
        fn sys_c(mut log: ResMut<Log>) {
            log.entries.push("C".to_string());
        }

        let mut world = World::new();
        world.insert_resource(Log {
            entries: Vec::new(),
        });

        let mut schedule = Schedule::new();
        schedule.add_system_in_set::<SetC, _>(Phase::Update, sys_c);
        schedule.add_system_in_set::<SetA, _>(Phase::Update, sys_a);
        schedule.add_system_in_set::<SetB, _>(Phase::Update, sys_b);
        schedule.configure_set_order_typed::<SetA, SetB>(Phase::Update);
        schedule.configure_set_order_typed::<SetB, SetC>(Phase::Update);
        schedule.run_once(&mut world);

        let log = world.resource::<Log>();
        assert_eq!(log.entries, vec!["A", "B", "C"]);
    }

    #[test]
    fn typed_set_in_set_builder() {
        use crate::schedule::set::IntoSystemConfig;

        fn sys_a(mut log: ResMut<Log>) {
            log.entries.push("A".to_string());
        }
        fn sys_b(mut log: ResMut<Log>) {
            log.entries.push("B".to_string());
        }

        let mut world = World::new();
        world.insert_resource(Log {
            entries: Vec::new(),
        });

        let mut schedule = Schedule::new();
        schedule.add_system_config(Phase::Update, sys_b.in_set::<SetB>());
        schedule.add_system_config(Phase::Update, sys_a.in_set::<SetA>());
        schedule.configure_set_order_typed::<SetA, SetB>(Phase::Update);
        schedule.run_once(&mut world);

        let log = world.resource::<Log>();
        assert_eq!(log.entries, vec!["A", "B"]);
    }

    #[test]
    fn typed_set_interop_with_string_sets() {
        fn sys_typed(mut log: ResMut<Log>) {
            log.entries.push("typed".to_string());
        }
        fn sys_string(mut log: ResMut<Log>) {
            log.entries.push("string".to_string());
        }

        let mut world = World::new();
        world.insert_resource(Log {
            entries: Vec::new(),
        });

        let mut schedule = Schedule::new();
        schedule.add_system_in_set::<SetA, _>(Phase::Update, sys_typed);
        schedule.add_system_to_set(Phase::Update, "SetB", sys_string);
        schedule.configure_set_order(Phase::Update, SetA::label(), "SetB");
        schedule.run_once(&mut world);

        let log = world.resource::<Log>();
        assert_eq!(log.entries, vec!["typed", "string"]);
    }

    #[test]
    fn typed_set_mixed_ordering() {
        fn sys_a(mut log: ResMut<Log>) {
            log.entries.push("A".to_string());
        }
        fn sys_b(mut log: ResMut<Log>) {
            log.entries.push("B".to_string());
        }

        let mut world = World::new();
        world.insert_resource(Log {
            entries: Vec::new(),
        });

        let mut schedule = Schedule::new();
        schedule.add_system_in_set::<SetB, _>(Phase::Update, sys_b);
        schedule.add_system_to_set(Phase::Update, "SetA", sys_a);
        schedule.configure_set_order(Phase::Update, "SetA", SetB::label());
        schedule.run_once(&mut world);

        let log = world.resource::<Log>();
        assert_eq!(log.entries, vec!["A", "B"]);
    }

    // -- FixedUpdate multi-iteration tests -----------------------------------

    #[test]
    fn fixed_update_runs_zero_times_when_delta_too_small() {
        fn fixed_sys(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }

        let mut world = World::new();
        world.insert_resource(Counter { value: 0 });
        let mut fs = FixedTimestep::new();
        fs.fixed_delta_secs = 0.02;
        fs.delta_secs = 0.01; // less than one fixed step
        world.insert_resource(fs);

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::FixedUpdate, fixed_sys);
        schedule.run_once(&mut world);

        assert_eq!(world.resource::<Counter>().value, 0);
    }

    #[test]
    fn fixed_update_runs_once_when_delta_equals_fixed() {
        fn fixed_sys(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }

        let mut world = World::new();
        world.insert_resource(Counter { value: 0 });
        let mut fs = FixedTimestep::new();
        fs.fixed_delta_secs = 0.02;
        fs.delta_secs = 0.02;
        world.insert_resource(fs);

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::FixedUpdate, fixed_sys);
        schedule.run_once(&mut world);

        assert_eq!(world.resource::<Counter>().value, 1);
    }

    #[test]
    fn fixed_update_runs_multiple_times() {
        fn fixed_sys(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }

        let mut world = World::new();
        world.insert_resource(Counter { value: 0 });
        let mut fs = FixedTimestep::new();
        fs.fixed_delta_secs = 0.02;
        fs.delta_secs = 0.05; // enough for 2 iterations (0.04), remainder 0.01
        world.insert_resource(fs);

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::FixedUpdate, fixed_sys);
        schedule.run_once(&mut world);

        assert_eq!(world.resource::<Counter>().value, 2);
        // Accumulator should have ~0.01 leftover
        let acc = world.resource::<FixedTimestep>().accumulator;
        assert!((acc - 0.01).abs() < 1e-6);
    }

    #[test]
    fn fixed_update_accumulates_across_frames() {
        fn fixed_sys(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }

        let mut world = World::new();
        world.insert_resource(Counter { value: 0 });
        let mut fs = FixedTimestep::new();
        fs.fixed_delta_secs = 0.02;
        fs.delta_secs = 0.015; // not enough for one step
        world.insert_resource(fs);

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::FixedUpdate, fixed_sys);

        // Frame 1: accumulator = 0.015, no iteration
        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Counter>().value, 0);

        // Frame 2: accumulator = 0.015 + 0.015 = 0.03, one iteration
        world.resource_mut::<FixedTimestep>().delta_secs = 0.015;
        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Counter>().value, 1);
        let acc = world.resource::<FixedTimestep>().accumulator;
        assert!((acc - 0.01).abs() < 1e-6);
    }

    #[test]
    fn fixed_update_capped_at_max_iterations() {
        fn fixed_sys(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }

        let mut world = World::new();
        world.insert_resource(Counter { value: 0 });
        let mut fs = FixedTimestep::new();
        fs.fixed_delta_secs = 0.02;
        fs.max_iterations = 4;
        fs.delta_secs = 1.0; // enough for 50 iterations, but capped at 4
        world.insert_resource(fs);

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::FixedUpdate, fixed_sys);
        schedule.run_once(&mut world);

        assert_eq!(world.resource::<Counter>().value, 4);
        // Accumulator should be clamped to at most fixed_dt
        let acc = world.resource::<FixedTimestep>().accumulator;
        assert!(acc <= 0.02 + 1e-6);
    }

    #[test]
    fn fixed_update_in_fixed_update_flag() {
        fn check_flag(fs: Res<FixedTimestep>, mut log: ResMut<Log>) {
            log.entries.push(format!("in_fixed={}", fs.in_fixed_update));
        }

        let mut world = World::new();
        world.insert_resource(Log {
            entries: Vec::new(),
        });
        let mut fs = FixedTimestep::new();
        fs.fixed_delta_secs = 0.02;
        fs.delta_secs = 0.02;
        world.insert_resource(fs);

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::FixedUpdate, check_flag);
        schedule.run_once(&mut world);

        let log = world.resource::<Log>();
        assert_eq!(log.entries, vec!["in_fixed=true"]);
        // After run_once completes, flag should be cleared
        assert!(!world.resource::<FixedTimestep>().in_fixed_update);
    }

    #[test]
    fn fixed_update_without_resource_runs_once() {
        fn fixed_sys(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }

        let mut world = World::new();
        world.insert_resource(Counter { value: 0 });
        // No FixedTimestep resource inserted

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::FixedUpdate, fixed_sys);
        schedule.run_once(&mut world);

        // Legacy behavior: runs exactly once
        assert_eq!(world.resource::<Counter>().value, 1);
    }

    #[test]
    fn fixed_update_commands_flush_between_iterations() {
        fn spawn_entity(mut cmds: Commands) {
            cmds.spawn_empty();
        }

        let mut world = World::new();
        let mut fs = FixedTimestep::new();
        fs.fixed_delta_secs = 0.02;
        fs.delta_secs = 0.06; // 3 iterations
        world.insert_resource(fs);

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::FixedUpdate, spawn_entity);
        schedule.run_once(&mut world);

        // Each iteration spawns 1 entity, commands flush between iterations
        assert_eq!(world.alive_count(), 3);
    }

    #[test]
    fn fixed_update_interleaved_with_other_phases() {
        fn early_sys(mut log: ResMut<Log>) {
            log.entries.push("early".to_string());
        }
        fn fixed_sys(mut log: ResMut<Log>) {
            log.entries.push("fixed".to_string());
        }
        fn update_sys(mut log: ResMut<Log>) {
            log.entries.push("update".to_string());
        }

        let mut world = World::new();
        world.insert_resource(Log {
            entries: Vec::new(),
        });
        let mut fs = FixedTimestep::new();
        fs.fixed_delta_secs = 0.02;
        fs.delta_secs = 0.05; // 2 iterations
        world.insert_resource(fs);

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::EarlyUpdate, early_sys);
        schedule.add_system(Phase::FixedUpdate, fixed_sys);
        schedule.add_system(Phase::Update, update_sys);
        schedule.run_once(&mut world);

        let log = world.resource::<Log>();
        assert_eq!(log.entries, vec!["early", "fixed", "fixed", "update"]);
    }

    // -- Delayed destroy integration tests -----------------------------------

    #[test]
    fn delayed_destroy_ticked_during_update_phase() {
        use crate::command::{CommandQueue, Commands};
        use crate::world_cell::UnsafeWorldCell;

        let mut world = World::new();
        let e = world.spawn();

        // Queue a 0.05 s delayed destroy.
        let mut queue = CommandQueue::new();
        {
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut cmds = Commands::new(&mut queue, cell);
            cmds.despawn_delayed(e, 0.05);
        }
        queue.apply(&mut world);
        assert!(world.is_alive(e));

        // Set up a FixedTimestep so delta_secs is readable by the scheduler.
        let mut fs = FixedTimestep::new();
        fs.fixed_delta_secs = 1.0; // large so FixedUpdate never fires
        fs.delta_secs = 0.03;
        world.insert_resource(fs);

        let mut schedule = Schedule::new();

        // Frame 1: delta 0.03 -- timer at 0.02, entity still alive.
        schedule.run_once(&mut world);
        assert!(world.is_alive(e));

        // Frame 2: delta 0.03 -- timer at -0.01, entity despawned.
        world.resource_mut::<FixedTimestep>().delta_secs = 0.03;
        schedule.run_once(&mut world);
        assert!(!world.is_alive(e));
    }
}

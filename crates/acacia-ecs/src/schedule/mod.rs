pub mod executor;
pub mod graph;
pub mod phase;
pub mod set;

pub use executor::{ExecutionPlacement, PhaseExecutor, ScheduleNodeKey};
pub use phase::Phase;
pub use set::{IntoSystemConfig, SystemConfig, SystemSet};

use std::any::TypeId;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::resource::Resource;
use crate::system::function_system::IntoSystem;
use crate::system::function_system::System;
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

    pub fn add_schedule_thread_system<Params>(
        &mut self,
        phase: Phase,
        system: impl IntoSystem<Params, System: 'static>,
    ) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.add_schedule_thread_system(Box::new(system.into_system()));
        self.initialized = false;
        self
    }

    pub fn add_schedule_thread_system_to_set<Params>(
        &mut self,
        phase: Phase,
        set: &str,
        system: impl IntoSystem<Params, System: 'static>,
    ) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.add_schedule_thread_system_to_set(set, Box::new(system.into_system()));
        self.initialized = false;
        self
    }

    pub fn upsert_system<Params>(
        &mut self,
        phase: Phase,
        key: ScheduleNodeKey,
        set: &str,
        placement: ExecutionPlacement,
        system: impl IntoSystem<Params, System: 'static>,
    ) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.upsert_system(key, set, placement, Box::new(system.into_system()));
        self.initialized = false;
        self
    }

    pub fn upsert_boxed_system(
        &mut self,
        phase: Phase,
        key: ScheduleNodeKey,
        set: &str,
        placement: ExecutionPlacement,
        system: Box<dyn System>,
    ) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.upsert_system(key, set, placement, system);
        self.initialized = false;
        self
    }

    pub fn upsert_exclusive_system(
        &mut self,
        phase: Phase,
        key: ScheduleNodeKey,
        set: &str,
        system: impl FnMut(&mut World) + Send + 'static,
    ) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.upsert_exclusive_system(key, set, Box::new(system));
        self.initialized = false;
        self
    }

    pub fn remove_node(&mut self, phase: Phase, key: ScheduleNodeKey) -> bool {
        let removed = self
            .phases
            .get_mut(&phase)
            .is_some_and(|executor| executor.remove_node(key));
        self.initialized &= !removed;
        removed
    }

    /// Add an exclusive system to the given phase. Exclusive systems receive
    /// `&mut World` directly and default to the phase tail. Commands from all
    /// ordered predecessors are applied before the callback runs.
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
    /// systems receive `&mut World` directly and honor `configure_set_order`
    /// relative to every node in the same phase.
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

    pub fn clear_set_ordering_with_prefix(&mut self, phase: Phase, prefix: &str) -> &mut Self {
        if let Some(executor) = self.phases.get_mut(&phase) {
            executor.clear_set_ordering_with_prefix(prefix);
            self.initialized = false;
        }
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
                    let per_system = self.run_fixed_update(world, true);
                    timings[i] = start.elapsed().as_secs_f64() * 1_000_000.0;
                    for (name, dur) in per_system {
                        system_timings.push(SystemTimingEntry {
                            name,
                            phase: phase_name.to_string(),
                            duration_us: dur,
                        });
                    }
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
                    let _ = self.run_fixed_update(world, false);
                } else if let Some(executor) = self.phases.get_mut(phase) {
                    executor.run(world);
                }
            }
        }
    }

    /// Run the FixedUpdate phase 0..N times based on the [`FixedTimestep`]
    /// accumulator. Falls back to a single run if no `FixedTimestep` resource
    /// is present.
    fn run_fixed_update(&mut self, world: &mut World, profiled: bool) -> Vec<(String, f64)> {
        let executor = match self.phases.get_mut(&Phase::FixedUpdate) {
            Some(e) => e as *mut PhaseExecutor,
            None => return Vec::new(),
        };
        let mut timings = Vec::new();

        // Read timestep parameters from the resource.
        let (fixed_dt, max_iter) = if let Some(fs) = world.get_resource::<FixedTimestep>() {
            (fs.fixed_delta_secs, fs.max_iterations)
        } else {
            // No FixedTimestep resource -- run once (legacy behavior).
            // SAFETY: executor pointer is valid; we hold &mut self.
            if profiled {
                timings.extend(unsafe { &mut *executor }.run_profiled(world));
            } else {
                unsafe { &mut *executor }.run(world);
            }
            return timings;
        };

        // Feed the frame's variable delta into the accumulator.
        let frame_delta = world.resource::<FixedTimestep>().delta_secs;
        world.resource_mut::<FixedTimestep>().accumulator += frame_delta;

        let mut iterations = 0u32;
        while world.resource::<FixedTimestep>().accumulator >= fixed_dt && iterations < max_iter {
            world.resource_mut::<FixedTimestep>().in_fixed_update = true;

            // SAFETY: executor pointer is valid; we hold &mut self and the
            // borrow to the FixedTimestep resource is not active here.
            if profiled {
                timings.extend(unsafe { &mut *executor }.run_profiled(world));
            } else {
                unsafe { &mut *executor }.run(world);
            }

            world.resource_mut::<FixedTimestep>().accumulator -= fixed_dt;
            iterations += 1;
        }

        world.resource_mut::<FixedTimestep>().in_fixed_update = false;

        // Clamp accumulator to avoid unbounded growth if max_iter was hit.
        if world.resource::<FixedTimestep>().accumulator > fixed_dt {
            world.resource_mut::<FixedTimestep>().accumulator = fixed_dt;
        }

        timings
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
mod tests;

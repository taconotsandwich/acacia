pub mod executor;
pub mod graph;
mod panic_cleanup;
pub mod phase;
mod ready;
mod run;
pub mod set;

pub use executor::{ExecutionPlacement, PhaseExecutor, ScheduleNodeKey};
pub use panic_cleanup::SchedulePanicCleanup;
pub use phase::{FrameExecution, Phase};
pub use ready::{ReadyExecutor, ReadyRoute, maximum_frontier_width};
pub use set::{IntoSystemConfig, SystemConfig, SystemSet};

use acacia_core::__private::collections::{HashMap, HashSet};
#[cfg(any(feature = "profiler", all(test, feature = "std")))]
use alloc::string::String;
use alloc::{boxed::Box, vec::Vec};
use core::any::TypeId;
#[cfg(any(feature = "profiler", all(test, feature = "std")))]
use core::cell::RefCell;

use crate::resource::Resource;
use crate::system::function_system::IntoSystem;
use crate::system::function_system::System;
use crate::world::World;

// ---------------------------------------------------------------------------
// Fixed timestep configuration (read by the scheduler)
// ---------------------------------------------------------------------------

/// Canonical engine fixed-step duration: 60 authoritative ticks per second.
pub const DEFAULT_FIXED_DELTA_SECS: f32 = 1.0 / 60.0;

/// Resource that drives the FixedUpdate multi-iteration loop.
///
/// Insert this into the `World` before the first frame. The scheduler reads
/// `delta_secs` (the variable frame delta written each frame by the `Time`
/// resource or equivalent) and runs the FixedUpdate phase 0..N times based on
/// the accumulated time.
pub struct FixedTimestep {
    /// Duration of one fixed step in seconds (default: 1/60).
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
    /// Number of fixed iterations entered since this clock was created.
    /// The scheduler increments this before running each iteration's systems.
    pub tick_count: u64,
}

impl FixedTimestep {
    pub fn new() -> Self {
        Self {
            fixed_delta_secs: DEFAULT_FIXED_DELTA_SECS,
            max_iterations: 8,
            accumulator: 0.0,
            delta_secs: 0.0,
            in_fixed_update: false,
            tick_count: 0,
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

/// Profiling granularity enforced by the scheduler.
#[cfg(any(feature = "profiler", all(test, feature = "std")))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ProfilingDetailLevel {
    /// Phase totals and fixed-update counts only.
    Minimal,
    /// Phase totals plus per-system timings without worker span collection.
    Standard,
    /// Per-system timings and full worker span/counter/gauge collection.
    #[default]
    Detailed,
}

#[cfg(feature = "profiler")]
impl From<acacia_profiler::ProfilerDetailLevel> for ProfilingDetailLevel {
    fn from(value: acacia_profiler::ProfilerDetailLevel) -> Self {
        match value {
            acacia_profiler::ProfilerDetailLevel::Minimal => Self::Minimal,
            acacia_profiler::ProfilerDetailLevel::Standard => Self::Standard,
            acacia_profiler::ProfilerDetailLevel::Detailed => Self::Detailed,
        }
    }
}

/// Timing for a single system within a phase.
#[cfg(any(feature = "profiler", all(test, feature = "std")))]
#[derive(Debug, Clone)]
pub struct SystemTimingEntry {
    pub name: String,
    pub phase: String,
    /// Frame-relative start offset in microseconds.
    pub start_us: f64,
    pub duration_us: f64,
    /// The thread the system ran on: 0 for the schedule thread, otherwise one
    /// more than the rayon worker's index.
    pub thread_index: usize,
    /// Whether the system took the whole world, and so ran as a barrier.
    pub exclusive: bool,
}

/// Raw timing data collected during a single frame.
#[cfg(any(feature = "profiler", all(test, feature = "std")))]
#[derive(Debug, Clone)]
pub struct FrameTimingData {
    /// Total frame time in microseconds.
    pub total_us: f64,
    /// Per-phase durations in microseconds, indexed by phase order
    /// (EarlyUpdate=0 .. PostRender=6).
    pub phase_us: [f64; 7],
    /// Number of fixed-update iterations executed this frame.
    pub fixed_update_iterations: u32,
    /// Per-system timing entries collected during this frame.
    pub system_timings: Vec<SystemTimingEntry>,
}

#[cfg(any(feature = "profiler", all(test, feature = "std")))]
thread_local! {
    static PROFILING_ENABLED: RefCell<bool> = const { RefCell::new(false) };
    static PROFILING_DETAIL: RefCell<ProfilingDetailLevel> = const { RefCell::new(ProfilingDetailLevel::Detailed) };
    static FRAME_TIMINGS: RefCell<Option<FrameTimingData>> = const { RefCell::new(None) };
}

/// Enable or disable per-frame timing collection in the scheduler.
#[cfg(any(feature = "profiler", all(test, feature = "std")))]
pub fn enable_profiling(enabled: bool) {
    PROFILING_ENABLED.with(|f| *f.borrow_mut() = enabled);
}

/// Configure scheduler profiling detail granularity for the current thread.
#[cfg(any(feature = "profiler", all(test, feature = "std")))]
pub fn set_profiling_detail(detail: impl Into<ProfilingDetailLevel>) {
    PROFILING_DETAIL.with(|d| *d.borrow_mut() = detail.into());
}

/// Take the most recent frame's timing data, if any. Clears the stored value.
#[cfg(any(feature = "profiler", all(test, feature = "std")))]
pub fn take_frame_timings() -> Option<FrameTimingData> {
    FRAME_TIMINGS.with(|ft| ft.borrow_mut().take())
}

struct FrameEndEntry {
    key: Option<ScheduleNodeKey>,
    system: fn(&mut World),
}

/// The complete schedule: a phase-keyed collection of executors.
pub struct Schedule {
    phases: HashMap<Phase, PhaseExecutor>,
    /// Frame-end systems. A frame that renders runs them as `PostRender`
    /// nodes; [`Schedule::end_unrendered_frame`] runs them for a frame that
    /// updates without rendering.
    frame_end: Vec<FrameEndEntry>,
    markers: HashSet<TypeId>,
    initialized: bool,
}

impl Schedule {
    pub fn new() -> Self {
        Self {
            phases: HashMap::new(),
            frame_end: Vec::new(),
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
    pub fn add_system<Params>(&mut self, phase: Phase, system: impl IntoSystem<Params, System: 'static>) -> &mut Self {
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
        if phase == Phase::PostRender {
            self.frame_end.retain(|entry| entry.key != Some(key));
        }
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
        if phase == Phase::PostRender {
            self.frame_end.retain(|entry| entry.key != Some(key));
        }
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
        executor.upsert_exclusive_system(key, set, system);
        if phase == Phase::PostRender {
            self.frame_end.retain(|entry| entry.key != Some(key));
        }
        self.initialized = false;
        self
    }

    pub fn remove_node(&mut self, phase: Phase, key: ScheduleNodeKey) -> bool {
        let removed = self
            .phases
            .get_mut(&phase)
            .is_some_and(|executor| executor.remove_node(key));
        if removed && phase == Phase::PostRender {
            self.frame_end.retain(|entry| entry.key != Some(key));
        }
        self.initialized &= !removed;
        removed
    }

    /// Add an exclusive system to the given phase. Exclusive systems receive
    /// `&mut World` directly and default to the phase tail. Commands from all
    /// ordered predecessors are applied before the callback runs.
    pub fn add_exclusive_system(&mut self, phase: Phase, system: impl FnMut(&mut World) + Send + 'static) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.add_exclusive_system(system);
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
        executor.add_exclusive_system_to_set(set, system);
        self.initialized = false;
        self
    }

    /// Add an exclusive system that ends every frame. A frame that renders
    /// runs it as a `PostRender` node, ordered there like any other exclusive
    /// system. A frame that updates without rendering has no `PostRender`; its
    /// driver ends it with [`Schedule::end_unrendered_frame`], which runs the
    /// system instead. No frame runs it twice.
    pub fn add_frame_end_system(&mut self, system: fn(&mut World)) -> &mut Self {
        self.add_exclusive_system(Phase::PostRender, system);
        self.frame_end.push(FrameEndEntry { key: None, system });
        self
    }

    /// Add an exclusive system to a named `PostRender` set that also runs when
    /// a frame ends without rendering.
    ///
    /// A frame that renders runs it in `Phase::PostRender`, honoring
    /// `configure_set_order` for `set`. A frame that updates without rendering
    /// runs it during [`Schedule::end_unrendered_frame`]. No frame runs it
    /// twice.
    pub fn add_frame_end_system_to_set(&mut self, set: &str, system: fn(&mut World)) -> &mut Self {
        self.add_exclusive_system_to_set(Phase::PostRender, set, system);
        self.frame_end.push(FrameEndEntry { key: None, system });
        self
    }

    /// Upsert a keyed exclusive system in a named `PostRender` set that also
    /// runs when a frame ends without rendering.
    ///
    /// Replacing an existing `key` updates both the `Phase::PostRender` node
    /// and the [`Schedule::end_unrendered_frame`] entry in place so reloads
    /// never duplicate it. Removing the `Phase::PostRender` node via
    /// [`Schedule::remove_node`] removes the matching frame-end entry too.
    pub fn upsert_frame_end_system(&mut self, key: ScheduleNodeKey, set: &str, system: fn(&mut World)) -> &mut Self {
        let executor = self.phases.entry(Phase::PostRender).or_default();
        executor.upsert_exclusive_system(key, set, system);
        if let Some(entry) = self.frame_end.iter_mut().find(|entry| entry.key == Some(key)) {
            entry.system = system;
        } else {
            self.frame_end.push(FrameEndEntry { key: Some(key), system });
        }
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

    /// Add a system with its set and its run conditions, as `.in_set()` and
    /// `.run_if()` give it, to a phase.
    pub fn add_system_config(&mut self, phase: Phase, config: SystemConfig) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.add_system_to_set(config.set_label, config.into_boxed_system());
        self.initialized = false;
        self
    }

    /// Configure ordering between typed sets within a phase.
    pub fn configure_set_order_typed<Before: SystemSet, After: SystemSet>(&mut self, phase: Phase) -> &mut Self {
        let executor = self.phases.entry(phase).or_default();
        executor.configure_set_order_typed::<Before, After>();
        self.initialized = false;
        self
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
#[path = "../tests/schedule/mod.rs"]
mod tests;

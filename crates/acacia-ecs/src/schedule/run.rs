use acacia_core::__private::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use alloc::{string::String, vec::Vec};

use crate::world::World;

use super::{panic_cleanup, FixedTimestep, FrameExecution, Phase, PhaseExecutor, Schedule};
#[cfg(any(feature = "profiler", all(test, feature = "std")))]
use super::{FrameTimingData, SystemTimingEntry, FRAME_TIMINGS, PROFILING_ENABLED};

impl Schedule {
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
    /// When profiling is enabled via [`super::enable_profiling`], phase durations are
    /// recorded and can be retrieved with [`super::take_frame_timings`].
    pub fn run_once(&mut self, world: &mut World) {
        self.run_frame(world, FrameExecution::UpdateAndRender);
    }

    /// Run only the update phases, render phases, or both for one frame.
    pub fn run_frame(&mut self, world: &mut World, execution: FrameExecution) {
        let result = catch_unwind(AssertUnwindSafe(|| self.run_frame_inner(world, execution)));
        if let Err(payload) = result {
            panic_cleanup::run(world);
            resume_unwind(payload);
        }
    }

    fn run_frame_inner(&mut self, world: &mut World, execution: FrameExecution) {
        if !self.initialized {
            self.initialize(world);
        }

        let frame_delta = if execution.updates() {
            world.swap_events();
            world
                .get_resource::<FixedTimestep>()
                .map(|fixed| fixed.delta_secs)
                .unwrap_or(0.0)
        } else {
            0.0
        };

        #[cfg(any(feature = "profiler", all(test, feature = "std")))]
        if PROFILING_ENABLED.with(|enabled| *enabled.borrow()) {
            self.run_profiled_frame(world, frame_delta, execution);
            return;
        }

        self.run_unprofiled_frame(world, frame_delta, execution);
    }

    #[cfg(any(feature = "profiler", all(test, feature = "std")))]
    fn run_profiled_frame(
        &mut self,
        world: &mut World,
        frame_delta: f32,
        execution: FrameExecution,
    ) {
        let frame_start = std::time::Instant::now();
        let mut timings = [0.0f64; 7];
        let mut system_timings = Vec::new();

        for (index, phase) in Phase::all_in_order().iter().enumerate() {
            if !execution.includes(*phase) {
                continue;
            }
            if *phase == Phase::Update {
                world.tick_delayed_destroys(frame_delta);
            }
            let phase_name = phase.as_str();
            if *phase == Phase::FixedUpdate {
                let start = std::time::Instant::now();
                let entries = self.run_fixed_update::<true>(world);
                timings[index] = start.elapsed().as_secs_f64() * 1_000_000.0;
                append_system_timings(&mut system_timings, phase_name, entries);
            } else if let Some(executor) = self.phases.get_mut(phase) {
                let start = std::time::Instant::now();
                let entries = executor.run_profiled(world);
                timings[index] = start.elapsed().as_secs_f64() * 1_000_000.0;
                append_system_timings(&mut system_timings, phase_name, entries);
            }
        }

        FRAME_TIMINGS.with(|frame_timings| {
            *frame_timings.borrow_mut() = Some(FrameTimingData {
                total_us: frame_start.elapsed().as_secs_f64() * 1_000_000.0,
                phase_us: timings,
                system_timings,
            });
        });
    }

    fn run_unprofiled_frame(
        &mut self,
        world: &mut World,
        frame_delta: f32,
        execution: FrameExecution,
    ) {
        for phase in Phase::all_in_order() {
            if !execution.includes(*phase) {
                continue;
            }
            if *phase == Phase::Update {
                world.tick_delayed_destroys(frame_delta);
            }
            if *phase == Phase::FixedUpdate {
                let _ = self.run_fixed_update::<false>(world);
            } else if let Some(executor) = self.phases.get_mut(phase) {
                executor.run(world);
            }
        }
    }

    fn run_fixed_update<const PROFILED: bool>(&mut self, world: &mut World) -> Vec<(String, f64)> {
        let Some(executor) = self.phases.get_mut(&Phase::FixedUpdate) else {
            return Vec::new();
        };
        let mut timings = Vec::new();
        let fixed_config = world
            .get_resource::<FixedTimestep>()
            .map(|fixed| (fixed.fixed_delta_secs, fixed.max_iterations));
        let Some((fixed_delta, max_iterations)) = fixed_config else {
            run_fixed_executor::<PROFILED>(executor, world, &mut timings);
            return timings;
        };

        let frame_delta = world.resource::<FixedTimestep>().delta_secs;
        world.resource_mut::<FixedTimestep>().accumulator += frame_delta;
        let mut iterations = 0u32;
        while world.resource::<FixedTimestep>().accumulator >= fixed_delta
            && iterations < max_iterations
        {
            {
                let fixed = world.resource_mut::<FixedTimestep>();
                fixed.in_fixed_update = true;
                fixed.tick_count += 1;
            }
            run_fixed_executor::<PROFILED>(executor, world, &mut timings);
            world.resource_mut::<FixedTimestep>().accumulator -= fixed_delta;
            iterations += 1;
        }
        world.resource_mut::<FixedTimestep>().in_fixed_update = false;
        if world.resource::<FixedTimestep>().accumulator > fixed_delta {
            world.resource_mut::<FixedTimestep>().accumulator = fixed_delta;
        }
        timings
    }
}

#[cfg(any(feature = "profiler", all(test, feature = "std")))]
fn run_fixed_executor<const PROFILED: bool>(
    executor: &mut PhaseExecutor,
    world: &mut World,
    timings: &mut Vec<(String, f64)>,
) {
    if PROFILED {
        timings.extend(executor.run_profiled(world));
        return;
    }

    executor.run(world);
}

#[cfg(not(any(feature = "profiler", all(test, feature = "std"))))]
fn run_fixed_executor<const PROFILED: bool>(
    executor: &mut PhaseExecutor,
    world: &mut World,
    _timings: &mut Vec<(String, f64)>,
) {
    debug_assert!(!PROFILED, "profiled fixed updates require std");
    executor.run(world);
}

#[cfg(any(feature = "profiler", all(test, feature = "std")))]
fn append_system_timings(
    target: &mut Vec<SystemTimingEntry>,
    phase: &str,
    entries: Vec<(String, f64)>,
) {
    target.extend(
        entries
            .into_iter()
            .map(|(name, duration_us)| SystemTimingEntry {
                name,
                phase: phase.to_owned(),
                duration_us,
            }),
    );
}

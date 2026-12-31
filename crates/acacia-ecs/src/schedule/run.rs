use acacia_core::__private::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use alloc::vec::Vec;

use crate::world::World;

use super::executor::FrameOrigin;
use super::executor::NodeTiming;
#[cfg(any(feature = "profiler", all(test, feature = "std")))]
use super::{
    FRAME_TIMINGS, FrameTimingData, PROFILING_DETAIL, PROFILING_ENABLED, ProfilingDetailLevel, SystemTimingEntry,
};
use super::{FixedTimestep, FrameExecution, Phase, PhaseExecutor, Schedule, panic_cleanup};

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
        run_with_panic_cleanup(world, |world| self.run_frame_inner(world, execution));
    }

    /// End a frame whose update phases ran and whose render phases will not:
    /// run the frame-end systems that a frame which renders runs at
    /// `PostRender`, in `PostRender`'s order, set ordering included. A driver
    /// that runs the two halves of a frame separately calls this in place of
    /// the render half when it does not render.
    pub fn end_unrendered_frame(&self, world: &mut World) {
        let Some(post_render) = self.phases.get(&Phase::PostRender) else {
            return;
        };
        run_with_panic_cleanup(world, |world| post_render.run_frame_end(world));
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
    fn run_profiled_frame(&mut self, world: &mut World, frame_delta: f32, execution: FrameExecution) {
        #[cfg(not(target_arch = "wasm32"))]
        use std::time::Instant;
        #[cfg(target_arch = "wasm32")]
        use web_time::Instant;

        let detail = PROFILING_DETAIL.with(|d| *d.borrow());
        let collect_systems = detail != ProfilingDetailLevel::Minimal;
        let collect_spans = detail == ProfilingDetailLevel::Detailed;

        let frame_start = Instant::now();
        #[cfg(feature = "profiler")]
        if collect_spans {
            acacia_profiler::scope::set_frame_origin(frame_start);
        }

        let mut timings = [0.0f64; 7];
        let mut system_timings = Vec::new();
        let mut fixed_update_iterations = 0u32;

        for (index, phase) in Phase::all_in_order().iter().enumerate() {
            if !execution.includes(*phase) {
                continue;
            }
            if *phase == Phase::Update {
                world.tick_delayed_destroys(frame_delta);
            }
            let phase_name = phase.as_str();
            if *phase == Phase::FixedUpdate {
                let start = Instant::now();
                let (entries, iterations) = if collect_systems {
                    self.run_fixed_update::<true>(world, Some(frame_start), collect_spans)
                } else {
                    self.run_fixed_update::<false>(world, None, false)
                };
                timings[index] = start.elapsed().as_secs_f64() * 1_000_000.0;
                fixed_update_iterations = iterations;
                if collect_systems {
                    append_system_timings(&mut system_timings, phase_name, entries);
                }
            } else if let Some(executor) = self.phases.get_mut(phase) {
                let start = Instant::now();
                if collect_systems {
                    let entries = executor.run_profiled_from(world, Some(frame_start), collect_spans);
                    timings[index] = start.elapsed().as_secs_f64() * 1_000_000.0;
                    append_system_timings(&mut system_timings, phase_name, entries);
                } else {
                    executor.run(world);
                    timings[index] = start.elapsed().as_secs_f64() * 1_000_000.0;
                }
            }
        }

        FRAME_TIMINGS.with(|frame_timings| {
            *frame_timings.borrow_mut() = Some(FrameTimingData {
                total_us: frame_start.elapsed().as_secs_f64() * 1_000_000.0,
                phase_us: timings,
                fixed_update_iterations,
                system_timings,
            });
        });
    }

    fn run_unprofiled_frame(&mut self, world: &mut World, frame_delta: f32, execution: FrameExecution) {
        for phase in Phase::all_in_order() {
            if !execution.includes(*phase) {
                continue;
            }
            if *phase == Phase::Update {
                world.tick_delayed_destroys(frame_delta);
            }
            if *phase == Phase::FixedUpdate {
                let _ = self.run_fixed_update::<false>(world, None, false);
            } else if let Some(executor) = self.phases.get_mut(phase) {
                executor.run(world);
            }
        }
    }

    fn run_fixed_update<const PROFILED: bool>(
        &mut self,
        world: &mut World,
        frame_origin: FrameOrigin,
        collect_spans: bool,
    ) -> (Vec<NodeTiming>, u32) {
        let Some(executor) = self.phases.get_mut(&Phase::FixedUpdate) else {
            return (Vec::new(), 0);
        };
        let mut timings = Vec::new();
        let fixed_config = world
            .get_resource::<FixedTimestep>()
            .map(|fixed| (fixed.fixed_delta_secs, fixed.max_iterations));
        let Some((fixed_delta, max_iterations)) = fixed_config else {
            run_fixed_executor::<PROFILED>(executor, world, frame_origin, collect_spans, &mut timings);
            return (timings, 1);
        };

        let frame_delta = world.resource::<FixedTimestep>().delta_secs;
        world.resource_mut::<FixedTimestep>().accumulator += frame_delta;
        let mut iterations = 0u32;
        while world.resource::<FixedTimestep>().accumulator >= fixed_delta && iterations < max_iterations {
            {
                let mut fixed = world.resource_mut::<FixedTimestep>();
                fixed.in_fixed_update = true;
                fixed.tick_count += 1;
            }
            run_fixed_executor::<PROFILED>(executor, world, frame_origin, collect_spans, &mut timings);
            world.resource_mut::<FixedTimestep>().accumulator -= fixed_delta;
            iterations += 1;
        }
        world.resource_mut::<FixedTimestep>().in_fixed_update = false;
        if world.resource::<FixedTimestep>().accumulator > fixed_delta {
            world.resource_mut::<FixedTimestep>().accumulator = fixed_delta;
        }
        (timings, iterations)
    }
}

/// Run schedule work, restoring the world's schedule state before a panic
/// from any of its systems escapes.
fn run_with_panic_cleanup(world: &mut World, work: impl FnOnce(&mut World)) {
    let result = catch_unwind(AssertUnwindSafe(|| work(world)));
    if let Err(payload) = result {
        panic_cleanup::run(world);
        resume_unwind(payload);
    }
}

#[cfg(any(feature = "profiler", all(test, feature = "std")))]
fn run_fixed_executor<const PROFILED: bool>(
    executor: &mut PhaseExecutor,
    world: &mut World,
    frame_origin: FrameOrigin,
    collect_spans: bool,
    timings: &mut Vec<NodeTiming>,
) {
    if PROFILED {
        timings.extend(executor.run_profiled_from(world, frame_origin, collect_spans));
        return;
    }

    executor.run(world);
}

#[cfg(not(any(feature = "profiler", all(test, feature = "std"))))]
fn run_fixed_executor<const PROFILED: bool>(
    executor: &mut PhaseExecutor,
    world: &mut World,
    _frame_origin: FrameOrigin,
    _collect_spans: bool,
    _timings: &mut Vec<NodeTiming>,
) {
    debug_assert!(!PROFILED, "profiled fixed updates require std");
    executor.run(world);
}

#[cfg(any(feature = "profiler", all(test, feature = "std")))]
fn append_system_timings(target: &mut Vec<SystemTimingEntry>, phase: &str, entries: Vec<NodeTiming>) {
    target.extend(entries.into_iter().map(|timing| SystemTimingEntry {
        name: timing.name,
        phase: phase.to_owned(),
        start_us: timing.start_us,
        duration_us: timing.duration_us,
        thread_index: timing.thread,
        exclusive: timing.exclusive,
    }));
}

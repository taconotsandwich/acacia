#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use acacia_ecs::Phase;
use acacia_ecs::resource::Resource;
use acacia_ecs::schedule::{enable_profiling, set_profiling_detail, take_frame_timings};
use acacia_profiler::{PhaseTimings, ProfilerConfig, ProfilerDetailLevel, ProfilerFrame, ProfilerState, SystemTiming};

use crate::App;
use crate::plugin::Plugin;

/// Newtype wrapper so `ProfilerConfig` can be stored as an ECS resource.
pub struct ProfilerConfigRes(pub ProfilerConfig);
impl Resource for ProfilerConfigRes {}

/// Newtype wrapper so `ProfilerState` can be stored as an ECS resource.
pub struct ProfilerStateRes(pub ProfilerState);
impl Resource for ProfilerStateRes {}

/// Frame counter used internally by the profiler system.
#[derive(Default)]
struct ProfilerFrameCounter {
    next: u64,
    current: Option<u64>,
    previous: Option<u64>,
}
impl Resource for ProfilerFrameCounter {}

struct ProfilerSchedulerState {
    enabled: bool,
    detail_level: ProfilerDetailLevel,
}
impl Resource for ProfilerSchedulerState {}

/// Staging area for delayed GPU timings, keyed by their original frame number.
///
/// The render system writes to this resource after reading back GPU
/// timestamps; the profiler system drains it in `EarlyUpdate`.
#[cfg(feature = "profiler-gpu")]
pub struct PendingGpuPassTimings(pub Vec<acacia_profiler::GpuFrameTimings>);

#[cfg(feature = "profiler-gpu")]
impl Resource for PendingGpuPassTimings {}

#[cfg(feature = "profiler-gpu")]
fn drain_pending_gpu_pass_timings(pending: &mut PendingGpuPassTimings) -> Vec<acacia_profiler::GpuFrameTimings> {
    let mut drained = Vec::with_capacity(pending.0.len());
    drained.append(&mut pending.0);
    drained
}

/// Number of the frame currently being recorded by the profiler plugin.
pub fn profiler_frame_number(world: &acacia_ecs::World) -> Option<u64> {
    world
        .get_resource::<ProfilerFrameCounter>()
        .and_then(|counter| counter.current)
}

/// Plugin that collects per-frame timing data from the ECS scheduler.
///
/// Inserts `ProfilerConfigRes` and `ProfilerStateRes` as resources and
/// registers exclusive systems in `EarlyUpdate` that sync configuration
/// and finalize the previous frame's timing data into the profiler ring buffer.
///
/// When the `profiler-gpu` feature is enabled, also inserts
/// `PendingGpuPassTimings` so that the render system can deposit
/// resolved GPU timings for inclusion in each `ProfilerFrame`.
pub struct ProfilerPlugin;

impl Plugin for ProfilerPlugin {
    fn build(&self, app: &mut App) {
        let config = ProfilerConfig::default();
        let enabled = config.enabled;
        let detail_level = config.detail_level;
        let capacity = config.ring_buffer_capacity;

        app.add_resource(ProfilerConfigRes(config));
        app.add_resource(ProfilerStateRes(ProfilerState::new(capacity)));
        app.add_resource(ProfilerFrameCounter::default());
        app.add_resource(ProfilerSchedulerState { enabled, detail_level });

        #[cfg(feature = "profiler-gpu")]
        {
            app.add_resource(PendingGpuPassTimings(Vec::new()));
        }

        sync_runtime_state(enabled, detail_level);
        if !enabled {
            drain_stale_data(app.world_mut());
        }

        app.add_exclusive_system(Phase::EarlyUpdate, profiler_sync_scheduler);
        app.add_exclusive_system(Phase::EarlyUpdate, profiler_finalize);
    }
}

trait WorldAccessExt {
    fn world_mut(&mut self) -> &mut acacia_ecs::World;
}

impl WorldAccessExt for App {
    fn world_mut(&mut self) -> &mut acacia_ecs::World {
        &mut self.world
    }
}

fn sync_runtime_state(enabled: bool, detail_level: ProfilerDetailLevel) {
    enable_profiling(enabled);
    set_profiling_detail(detail_level);
    acacia_profiler::scope::set_enabled(enabled && detail_level == ProfilerDetailLevel::Detailed);
    #[cfg(feature = "profiler-tracy")]
    acacia_profiler::tracy::set_enabled(enabled);
}

fn drain_stale_data(world: &mut acacia_ecs::World) {
    let _ = take_frame_timings();
    acacia_profiler::scope::reset_thread_state();
    #[cfg(feature = "profiler-gpu")]
    if let Some(pending) = world.get_resource_mut::<PendingGpuPassTimings>() {
        pending.0.clear();
    }
    #[cfg(not(feature = "profiler-gpu"))]
    let _ = world;
}

fn profiler_sync_scheduler(world: &mut acacia_ecs::World) {
    let (enabled, detail_level) = {
        let config = &world.resource::<ProfilerConfigRes>().0;
        (config.enabled, config.detail_level)
    };
    // The scheduler chooses its profiled path before EarlyUpdate. An enable
    // transition here takes effect on the next frame, so this frame has no ID.
    let active = world.resource::<ProfilerSchedulerState>().enabled && enabled;
    let counter = world.resource_mut::<ProfilerFrameCounter>();
    counter.previous = counter.current.take();
    if active {
        counter.current = Some(counter.next);
        counter.next += 1;
    }

    let changed = {
        let state = world.resource_mut::<ProfilerSchedulerState>();
        let changed = state.enabled != enabled || state.detail_level != detail_level;
        state.enabled = enabled;
        state.detail_level = detail_level;
        changed
    };
    if changed {
        sync_runtime_state(enabled, detail_level);
        if !enabled {
            drain_stale_data(world);
        }
    }
}

fn profiler_finalize(world: &mut acacia_ecs::World) {
    let (enabled, detail_level) = {
        let config = &world.resource::<ProfilerConfigRes>().0;
        (config.enabled, config.detail_level)
    };
    if !enabled {
        return;
    }

    #[cfg(feature = "profiler-tracy")]
    acacia_profiler::tracy::frame_mark();

    if detail_level == ProfilerDetailLevel::Detailed {
        // Anchor custom-span start times to this frame's collection point so
        // SpanRecord.start_us is frame-relative (used by the Chrome/Perfetto export).
        acacia_profiler::scope::set_frame_origin(Instant::now());
    }

    if let (Some(timing_data), Some(frame_number)) = (
        take_frame_timings(),
        world.resource_mut::<ProfilerFrameCounter>().previous.take(),
    ) {
        let dur_from_us = |us: f64| std::time::Duration::from_secs_f64(us / 1_000_000.0);
        let phases = PhaseTimings {
            early_update: dur_from_us(timing_data.phase_us[0]),
            fixed_update: dur_from_us(timing_data.phase_us[1]),
            update: dur_from_us(timing_data.phase_us[2]),
            late_update: dur_from_us(timing_data.phase_us[3]),
            pre_render: dur_from_us(timing_data.phase_us[4]),
            render: dur_from_us(timing_data.phase_us[5]),
            post_render: dur_from_us(timing_data.phase_us[6]),
            fixed_update_iterations: timing_data.fixed_update_iterations,
        };

        let systems: Vec<SystemTiming> = timing_data
            .system_timings
            .into_iter()
            .map(|st| SystemTiming {
                name: st.name,
                phase: st.phase,
                start_us: st.start_us,
                duration_us: st.duration_us,
                thread_index: st.thread_index,
                exclusive: st.exclusive,
            })
            .collect();

        let (spans, dropped_spans, counters, gauges) = if detail_level == ProfilerDetailLevel::Detailed {
            let samples = acacia_profiler::scope::take_thread_samples();
            (samples.spans, samples.dropped_spans, samples.counters, samples.gauges)
        } else {
            (Vec::new(), 0, Vec::new(), Vec::new())
        };

        let frame = ProfilerFrame {
            frame_number,
            total_us: timing_data.total_us,
            dropped_spans,
            phases,
            systems,
            spans,
            counters,
            gauges,
            gpu_passes: vec![],
        };

        world.resource_mut::<ProfilerStateRes>().0.push(frame);
    }

    #[cfg(feature = "profiler-gpu")]
    {
        let timings = drain_pending_gpu_pass_timings(world.resource_mut::<PendingGpuPassTimings>());
        let state = &mut world.resource_mut::<ProfilerStateRes>().0;
        for frame in timings {
            state.append_gpu_passes(frame.frame_number, frame.passes);
        }
    }
}

#[cfg(test)]
pub(crate) struct TestProfilerLockGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    prev_enabled: bool,
}

#[cfg(test)]
impl Drop for TestProfilerLockGuard {
    fn drop(&mut self) {
        acacia_profiler::scope::reset_thread_state();
        acacia_profiler::scope::set_enabled(self.prev_enabled);
    }
}

#[cfg(test)]
pub(crate) fn lock_profiler_for_test(enabled: bool) -> TestProfilerLockGuard {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prev = acacia_profiler::scope::is_enabled();
    acacia_profiler::scope::reset_thread_state();
    acacia_profiler::scope::set_enabled(enabled);
    TestProfilerLockGuard {
        _lock: guard,
        prev_enabled: prev,
    }
}

#[cfg(test)]
#[path = "tests/profiler_plugin/mod.rs"]
mod tests;

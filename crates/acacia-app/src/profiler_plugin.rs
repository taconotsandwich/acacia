use acacia_ecs::resource::Resource;
use acacia_ecs::schedule::{enable_profiling, take_frame_timings};
use acacia_ecs::Phase;
use acacia_profiler::{FrameRecord, PhaseTimings, ProfilerConfig, ProfilerState, SystemTiming};

use crate::plugin::Plugin;
use crate::App;

/// Newtype wrapper so `ProfilerConfig` can be stored as an ECS resource.
pub struct ProfilerConfigRes(pub ProfilerConfig);
impl Resource for ProfilerConfigRes {}

/// Newtype wrapper so `ProfilerState` can be stored as an ECS resource.
pub struct ProfilerStateRes(pub ProfilerState);
impl Resource for ProfilerStateRes {}

/// Frame counter used internally by the profiler system.
struct ProfilerFrameCounter(u64);
impl Resource for ProfilerFrameCounter {}

struct ProfilerSchedulerState(bool);
impl Resource for ProfilerSchedulerState {}

/// Staging area: GPU pass timings resolved from the previous frame, waiting
/// to be attached to the current `FrameRecord`.
///
/// The render system writes to this resource after reading back GPU
/// timestamps; the profiler system drains it in `EarlyUpdate`.
#[cfg(feature = "profiler-gpu")]
pub struct PendingGpuPassTimings(pub Vec<acacia_profiler::GpuPassTiming>);

#[cfg(feature = "profiler-gpu")]
impl Resource for PendingGpuPassTimings {}

#[cfg(feature = "profiler-gpu")]
fn drain_pending_gpu_pass_timings(
    pending: &mut PendingGpuPassTimings,
) -> Vec<acacia_profiler::GpuPassTiming> {
    let mut drained = Vec::with_capacity(pending.0.len());
    drained.extend(pending.0.drain(..));
    drained
}

/// Plugin that collects per-frame timing data from the ECS scheduler.
///
/// Inserts `ProfilerConfigRes` and `ProfilerStateRes` as resources and
/// registers an exclusive system in `EarlyUpdate` that transfers the
/// previous frame's timing data into the profiler ring buffer.
///
/// When the `profiler-gpu` feature is enabled, also inserts
/// `PendingGpuPassTimings` so that the render system can deposit
/// resolved GPU timings for inclusion in each `FrameRecord`.
pub struct ProfilerPlugin;

impl Plugin for ProfilerPlugin {
    fn build(&self, app: &mut App) {
        let config = ProfilerConfig::default();
        let enabled = config.enabled;
        let capacity = config.ring_buffer_capacity;

        app.add_resource(ProfilerConfigRes(config));
        app.add_resource(ProfilerStateRes(ProfilerState::new(capacity)));
        app.add_resource(ProfilerFrameCounter(0));
        app.add_resource(ProfilerSchedulerState(enabled));

        #[cfg(feature = "profiler-gpu")]
        {
            app.add_resource(PendingGpuPassTimings(Vec::new()));
        }

        enable_profiling(enabled);
        if !enabled {
            let _ = take_frame_timings();
        }

        app.add_exclusive_system(Phase::EarlyUpdate, profiler_sync_scheduler);
        app.add_exclusive_system(Phase::EarlyUpdate, profiler_finalize);
    }
}

fn profiler_sync_scheduler(world: &mut acacia_ecs::World) {
    let enabled = world.resource::<ProfilerConfigRes>().0.enabled;
    let state = world.resource_mut::<ProfilerSchedulerState>();
    if state.0 != enabled {
        enable_profiling(enabled);
        if !enabled {
            let _ = take_frame_timings();
        }
        state.0 = enabled;
    }
}

fn profiler_finalize(world: &mut acacia_ecs::World) {
    let enabled = world.resource::<ProfilerConfigRes>().0.enabled;
    if !enabled {
        return;
    }

    // Anchor custom-span start times to this frame's collection point so
    // SpanRecord.start_us is frame-relative (used by the Chrome/Perfetto export).
    acacia_profiler::scope::set_frame_origin(std::time::Instant::now());

    if let Some(timing_data) = take_frame_timings() {
        let frame_number = {
            let counter = world.resource_mut::<ProfilerFrameCounter>();
            let n = counter.0;
            counter.0 += 1;
            n
        };

        let dur_from_us = |us: f64| std::time::Duration::from_secs_f64(us / 1_000_000.0);
        let phases = PhaseTimings {
            early_update: dur_from_us(timing_data.phase_us[0]),
            fixed_update: dur_from_us(timing_data.phase_us[1]),
            update: dur_from_us(timing_data.phase_us[2]),
            late_update: dur_from_us(timing_data.phase_us[3]),
            pre_render: dur_from_us(timing_data.phase_us[4]),
            render: dur_from_us(timing_data.phase_us[5]),
            post_render: dur_from_us(timing_data.phase_us[6]),
            fixed_update_iterations: 0,
        };

        let systems: Vec<SystemTiming> = timing_data
            .system_timings
            .into_iter()
            .map(|st| SystemTiming {
                name: st.name,
                phase: st.phase,
                duration_us: st.duration_us,
                thread_index: 0,
            })
            .collect();

        // Drain any pending GPU pass timings from the previous frame.
        #[cfg(feature = "profiler-gpu")]
        let gpu_passes = {
            let pending = world.resource_mut::<PendingGpuPassTimings>();
            drain_pending_gpu_pass_timings(pending)
        };
        #[cfg(not(feature = "profiler-gpu"))]
        let gpu_passes = vec![];

        // Drain the custom spans (`scope!()` / ScopeGuard) recorded on this
        // thread since the last frame. Empty when nothing is instrumented.
        let spans = acacia_profiler::scope::take_spans();

        let record = FrameRecord {
            frame_number,
            total_us: timing_data.total_us,
            phases,
            systems,
            spans,
            gpu_passes,
        };

        world.resource_mut::<ProfilerStateRes>().0.push(record);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_inserts_resources() {
        let mut app = App::new();
        app.add_plugin(ProfilerPlugin);

        assert!(app.world.get_resource::<ProfilerConfigRes>().is_some());
        assert!(app.world.get_resource::<ProfilerStateRes>().is_some());
        assert!(app.world.get_resource::<ProfilerFrameCounter>().is_some());
        assert!(app.world.get_resource::<ProfilerSchedulerState>().is_some());
    }

    #[test]
    fn profiler_is_disabled_by_default() {
        let mut app = App::new();
        app.add_plugin(ProfilerPlugin);

        app.update();
        app.update();
        app.update();

        let state = &app.world.resource::<ProfilerStateRes>().0;
        assert!(state.is_empty(), "expected no frames when disabled");
    }

    #[test]
    fn collects_timing_after_enabled_frames() {
        let mut app = App::new();
        app.add_plugin(ProfilerPlugin);

        app.world.resource_mut::<ProfilerConfigRes>().0.enabled = true;

        // Run a few frames so timing data is generated.
        app.update();
        app.update();
        app.update();

        // After at least 2 updates the profiler should have recorded
        // frames (the first update produces timing data consumed by the
        // second update's EarlyUpdate system).
        let state = &app.world.resource::<ProfilerStateRes>().0;
        assert!(
            !state.is_empty(),
            "expected at least 1 recorded frame, got {}",
            state.len()
        );
    }

    #[test]
    fn disabled_config_skips_collection() {
        let mut app = App::new();
        app.add_plugin(ProfilerPlugin);

        app.world.resource_mut::<ProfilerConfigRes>().0.enabled = true;
        app.update();

        app.world.resource_mut::<ProfilerStateRes>().0.clear();

        app.world.resource_mut::<ProfilerConfigRes>().0.enabled = false;

        app.update();
        app.update();
        app.update();

        let state = &app.world.resource::<ProfilerStateRes>().0;
        assert!(state.is_empty(), "expected no frames when disabled");
    }

    #[cfg(feature = "profiler-gpu")]
    #[test]
    fn draining_gpu_timings_preserves_pending_capacity() {
        let mut pending = PendingGpuPassTimings(Vec::new());
        pending.0.reserve(8);
        let capacity = pending.0.capacity();

        pending.0.push(acacia_profiler::GpuPassTiming {
            name: "main".to_string(),
            duration_us: 12.0,
        });
        let timings = drain_pending_gpu_pass_timings(&mut pending);

        assert_eq!(timings.len(), 1);
        assert!(pending.0.is_empty());
        assert_eq!(pending.0.capacity(), capacity);
    }
}

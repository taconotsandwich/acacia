use acacia_app::ProfilerConfigRes;
use acacia_profiler::{ProfilerConfig, ProfilerDetailLevel};

use super::*;

static PROFILER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct ScopeEnabledGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    prev: bool,
}

impl ScopeEnabledGuard {
    fn enable() -> Self {
        let lock = PROFILER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = acacia_profiler::scope::is_enabled();
        acacia_profiler::scope::reset_thread_state();
        acacia_profiler::scope::set_enabled(true);
        Self { _lock: lock, prev }
    }
}

impl Drop for ScopeEnabledGuard {
    fn drop(&mut self) {
        acacia_profiler::scope::reset_thread_state();
        acacia_profiler::scope::set_enabled(self.prev);
    }
}

#[test]
fn emits_pso_gauges_only_when_detailed_profiling_is_active() {
    let _guard = ScopeEnabledGuard::enable();
    let pipelines = PipelineCache::new();
    let mut world = World::new();

    emit_pipeline_statistics_gauges(&pipelines, &world);
    assert!(acacia_profiler::scope::take_gauges().is_empty());

    world.insert_resource(ProfilerConfigRes(ProfilerConfig {
        enabled: true,
        detail_level: ProfilerDetailLevel::Standard,
        ..ProfilerConfig::default()
    }));
    emit_pipeline_statistics_gauges(&pipelines, &world);
    assert!(acacia_profiler::scope::take_gauges().is_empty());

    world.resource_mut::<ProfilerConfigRes>().0.detail_level = ProfilerDetailLevel::Detailed;
    emit_pipeline_statistics_gauges(&pipelines, &world);
    let gauges = acacia_profiler::scope::take_gauges();
    assert!(gauges.iter().any(|g| g.name == "gpu.pso_hits"));
    assert!(gauges.iter().any(|g| g.name == "gpu.pso_render_builds"));
    assert!(gauges.iter().any(|g| g.name == "gpu.pso_live_shader_modules"));
}

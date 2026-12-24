use acacia_app::ProfilerConfigRes;
use acacia_profiler::{ProfilerConfig, ProfilerDetailLevel};

use super::*;
use crate::driver::tests::cpu_spans::ScopeRecording;

#[test]
fn emits_pso_gauges_only_when_detailed_profiling_is_active() {
    let _guard = ScopeRecording::set(true);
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

use super::*;
use acacia_ecs::schedule::FixedTimestep;

#[test]
fn plugin_inserts_resources() {
    let _guard = lock_profiler_for_test(false);
    let mut app = App::new();
    app.add_plugin(ProfilerPlugin);

    assert!(app.world.get_resource::<ProfilerConfigRes>().is_some());
    assert!(app.world.get_resource::<ProfilerStateRes>().is_some());
    assert!(app.world.get_resource::<ProfilerFrameCounter>().is_some());
    assert!(app.world.get_resource::<ProfilerSchedulerState>().is_some());
}

#[test]
fn profiler_is_disabled_by_default() {
    let _guard = lock_profiler_for_test(false);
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
    let _guard = lock_profiler_for_test(false);
    let mut app = App::new();
    app.add_plugin(ProfilerPlugin);

    app.world.resource_mut::<ProfilerConfigRes>().0.enabled = true;

    // Run a few frames so timing data is generated.
    app.update();
    app.update();
    app.update();

    let state = &app.world.resource::<ProfilerStateRes>().0;
    assert!(
        !state.is_empty(),
        "expected at least 1 recorded frame, got {}",
        state.len()
    );
}

#[test]
fn disabled_config_skips_collection_and_drains_stale_samples() {
    let _guard = lock_profiler_for_test(false);
    let mut app = App::new();
    app.add_plugin(ProfilerPlugin);

    {
        let cfg = &mut app.world.resource_mut::<ProfilerConfigRes>().0;
        cfg.enabled = true;
        cfg.detail_level = ProfilerDetailLevel::Detailed;
    }
    app.update();
    app.update();
    assert!(acacia_profiler::scope::is_enabled());
    acacia_profiler::scope::begin("stale_scope");
    acacia_profiler::scope::end();
    acacia_profiler::scope::counter_static("stale_counter", 7);

    app.world.resource_mut::<ProfilerStateRes>().0.clear();
    app.world.resource_mut::<ProfilerConfigRes>().0.enabled = false;

    app.update();
    app.update();
    app.update();

    assert!(!acacia_profiler::scope::is_enabled());
    assert!(acacia_profiler::scope::take_spans().is_empty());
    assert!(acacia_profiler::scope::take_counters().is_empty());
    let state = &app.world.resource::<ProfilerStateRes>().0;
    assert!(state.is_empty(), "expected no frames when disabled");
}

#[test]
fn detail_levels_control_systems_and_custom_telemetry() {
    let _guard = lock_profiler_for_test(false);
    let mut app = App::new();
    app.add_plugin(ProfilerPlugin);
    app.add_system(Phase::FixedUpdate, || {});
    app.add_system(Phase::Update, || {
        let _scope = acacia_profiler::ScopeGuard::new_static("detailed_only_scope");
        acacia_profiler::counter_static("detailed_counter", 2);
        acacia_profiler::gauge_static("detailed_gauge", 42.0);
    });
    app.add_exclusive_system(Phase::Update, |_world| {});
    let mut fixed = FixedTimestep::new();
    fixed.fixed_delta_secs = 0.01;
    fixed.delta_secs = 0.025;
    app.add_resource(fixed);

    {
        let cfg = &mut app.world.resource_mut::<ProfilerConfigRes>().0;
        cfg.enabled = true;
        cfg.detail_level = ProfilerDetailLevel::Minimal;
    }
    app.update();
    app.update();
    app.update();
    let minimal = app.world.resource::<ProfilerStateRes>().0.latest().unwrap().clone();
    assert!(!acacia_profiler::scope::is_enabled());
    assert!(minimal.systems.is_empty());
    assert!(minimal.spans.is_empty());
    assert!(minimal.phases.fixed_update_iterations >= 2);

    app.world.resource_mut::<ProfilerConfigRes>().0.detail_level = ProfilerDetailLevel::Detailed;
    app.update();
    app.update();
    app.update();
    let detailed = app.world.resource::<ProfilerStateRes>().0.latest().unwrap().clone();
    assert!(acacia_profiler::scope::is_enabled());
    assert!(detailed.systems.iter().any(|s| s.exclusive));
    assert!(detailed.spans.iter().any(|s| s.name == "detailed_only_scope"));
    assert!(
        detailed
            .counters
            .iter()
            .any(|c| c.name == "detailed_counter" && c.value == 2)
    );
    assert!(
        detailed
            .gauges
            .iter()
            .any(|g| g.name == "detailed_gauge" && g.value == 42.0)
    );
}

#[test]
fn activation_reserves_unique_ids_only_for_profiled_cpu_frames() {
    let _guard = lock_profiler_for_test(false);
    let mut app = App::new();
    app.add_plugin(ProfilerPlugin);
    app.world.resource_mut::<ProfilerConfigRes>().0.enabled = true;

    app.update();
    assert_eq!(profiler_frame_number(&app.world), None);
    app.update();
    assert_eq!(profiler_frame_number(&app.world), Some(0));
    app.update();
    assert_eq!(profiler_frame_number(&app.world), Some(1));
    assert!(app.world.resource::<ProfilerStateRes>().0.get(0).is_some());

    app.world.resource_mut::<ProfilerConfigRes>().0.enabled = false;
    app.update();
    assert_eq!(profiler_frame_number(&app.world), None);
    app.world.resource_mut::<ProfilerConfigRes>().0.enabled = true;
    app.update();
    assert_eq!(profiler_frame_number(&app.world), None);
    app.update();
    assert_eq!(profiler_frame_number(&app.world), Some(2));
    app.update();
    let state = &app.world.resource::<ProfilerStateRes>().0;
    assert!(state.get(1).is_none(), "the disabled frame must not be relabeled");
    assert!(state.get(2).is_some());
}

#[cfg(feature = "profiler-gpu")]
#[test]
fn completed_gpu_data_joins_its_reserved_cpu_frame() {
    let _guard = lock_profiler_for_test(false);
    let mut app = App::new();
    app.add_plugin(ProfilerPlugin);
    app.world.resource_mut::<ProfilerConfigRes>().0.enabled = true;
    app.update();
    app.update();
    let recorded = profiler_frame_number(&app.world).unwrap();
    app.world
        .resource_mut::<PendingGpuPassTimings>()
        .0
        .push(acacia_profiler::GpuFrameTimings {
            frame_number: recorded,
            passes: vec![acacia_profiler::GpuPassTiming {
                name: "original frame".into(),
                duration_us: 3.0,
            }],
        });
    app.update();
    app.update();
    let state = &app.world.resource::<ProfilerStateRes>().0;
    assert_eq!(state.get(recorded).unwrap().gpu_passes[0].name, "original frame");
    assert!(state.latest().unwrap().gpu_passes.is_empty());
}

#[cfg(feature = "profiler-gpu")]
#[test]
fn draining_gpu_timings_preserves_pending_capacity() {
    let mut pending = PendingGpuPassTimings(Vec::new());
    pending.0.reserve(8);
    let capacity = pending.0.capacity();

    pending.0.push(acacia_profiler::GpuFrameTimings {
        frame_number: 42,
        passes: vec![acacia_profiler::GpuPassTiming {
            name: "main".to_string(),
            duration_us: 12.0,
        }],
    });
    let timings = drain_pending_gpu_pass_timings(&mut pending);

    assert_eq!(timings.len(), 1);
    assert!(pending.0.is_empty());
    assert_eq!(pending.0.capacity(), capacity);
}

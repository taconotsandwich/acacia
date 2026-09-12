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

#[test]
fn activation_reserves_unique_ids_only_for_profiled_cpu_frames() {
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
    assert!(
        state.get(1).is_none(),
        "the disabled frame must not be relabeled"
    );
    assert!(state.get(2).is_some());
}

#[cfg(feature = "profiler-gpu")]
#[test]
fn completed_gpu_data_joins_its_reserved_cpu_frame() {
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
    assert_eq!(
        state.get(recorded).unwrap().gpu_passes[0].name,
        "original frame"
    );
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

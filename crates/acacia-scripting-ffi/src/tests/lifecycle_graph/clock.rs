use super::*;
use acacia_scripting_core::ffi::time::{
    acacia_time_get_fixed_elapsed, acacia_time_get_fixed_tick_count,
};
use acacia_scripting_core::schedule_sets::NATIVE_SCRIPTS_FIXED_UPDATE_SET;
use acacia_scripting_core::time::{install_script_time, TimeResource};

#[derive(Clone)]
struct Sample {
    script: u64,
    phase: ScriptDispatchPhase,
    tick: u64,
    elapsed: f64,
}

static SAMPLES: Mutex<Vec<Sample>> = Mutex::new(Vec::new());

pub(super) fn reset() {
    SAMPLES
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
}

pub(super) fn capture(script: u64, phase: ScriptDispatchPhase) {
    SAMPLES
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .push(Sample {
            script,
            phase,
            tick: acacia_time_get_fixed_tick_count(),
            elapsed: acacia_time_get_fixed_elapsed(),
        });
}

#[test]
fn declared_managed_and_native_callbacks_share_fixed_ticks_after_graph_rebuild() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut app = app_with_dispatcher();
    let mut fixed = acacia_ecs::FixedTimestep::with_fixed_delta(0.125);
    fixed.delta_secs = 0.125;
    app.world.insert_resource(fixed);
    let mask = CallbackMask(CallbackMask::CB_START | CallbackMask::CB_FIXED);
    for (id, declared) in [(1, true), (2, true), (3, false)] {
        register_type(&mut app, ScriptTypeId(id), mask, declared);
        attach(&mut app, ScriptTypeId(id), id + 10);
    }
    reconcile_managed_lifecycle_graph(&mut app);
    app.update();
    reset_capture();

    app.schedule.add_exclusive_system_to_set(
        Phase::FixedUpdate,
        NATIVE_SCRIPTS_FIXED_UPDATE_SET,
        |world| {
            let time = world.resource::<TimeResource>();
            SAMPLES
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(Sample {
                    script: 4,
                    phase: ScriptDispatchPhase::FixedUpdate,
                    tick: time.fixed_tick_count,
                    elapsed: time.fixed_elapsed,
                });
        },
    );
    install_script_time(&mut app);
    reconcile_managed_lifecycle_graph(&mut app);
    app.world
        .resource_mut::<acacia_ecs::FixedTimestep>()
        .delta_secs = 0.25;
    rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .unwrap()
        .install(|| app.update());

    let samples = SAMPLES
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    for script in 1..=4 {
        let values = samples
            .iter()
            .filter(|sample| {
                sample.script == script && sample.phase == ScriptDispatchPhase::FixedUpdate
            })
            .map(|sample| (sample.tick, sample.elapsed))
            .collect::<Vec<_>>();
        assert_eq!(values, [(2, 0.25), (3, 0.375)], "script {script}");
    }
    assert_eq!(
        acacia_time_get_fixed_tick_count(),
        0,
        "callback clock must not escape its world"
    );
}

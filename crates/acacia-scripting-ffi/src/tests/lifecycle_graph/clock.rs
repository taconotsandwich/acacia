use super::*;
use acacia_app::Time;
use acacia_script_time::schedule_sets::NATIVE_SCRIPTS_FIXED_UPDATE_SET;
use acacia_script_time::time::install_script_time;
use acacia_scripting_core::ffi::time::{
    acacia_time_get_fixed_elapsed, acacia_time_get_fixed_tick_count, acacia_time_get_paused, acacia_time_get_scale,
    acacia_time_set_paused, acacia_time_set_scale,
};
use acacia_scripting_core::{FfiBool, StatusCode, script_commands};

#[derive(Clone)]
struct Sample {
    script: u64,
    phase: ScriptDispatchPhase,
    tick: u64,
    elapsed: f64,
    /// The scale and pause this dispatch read before it set its own.
    read: (f32, bool),
    /// The statuses of the scale and pause sets this dispatch made, if it made them.
    sets: Option<(StatusCode, StatusCode)>,
    scale: f32,
    paused: bool,
}

static SAMPLES: Mutex<Vec<Sample>> = Mutex::new(Vec::new());

/// The scale and pause each listed script's Update dispatch sets.
static CLOCK_SETS: Mutex<Vec<(u64, f32, bool)>> = Mutex::new(Vec::new());

/// The scripts whose Update dispatch queues a command that reads `Time` when
/// the phase flushes it.
static FLUSH_READERS: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// The scale and pause those commands read from `Time`.
static FLUSH_READS: Mutex<Vec<(f32, bool)>> = Mutex::new(Vec::new());

pub(super) fn reset() {
    SAMPLES.lock().unwrap_or_else(|error| error.into_inner()).clear();
    CLOCK_SETS.lock().unwrap_or_else(|error| error.into_inner()).clear();
    FLUSH_READERS.lock().unwrap_or_else(|error| error.into_inner()).clear();
    FLUSH_READS.lock().unwrap_or_else(|error| error.into_inner()).clear();
}

fn read_clock_at_flush(script: u64) {
    FLUSH_READERS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .push(script);
}

fn set_clock_in_update(script: u64, scale: f32, paused: bool) {
    CLOCK_SETS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .push((script, scale, paused));
}

pub(super) fn capture(script: u64, phase: ScriptDispatchPhase) {
    if phase == ScriptDispatchPhase::Update
        && FLUSH_READERS
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .contains(&script)
    {
        script_commands::push_world_command(|world| {
            let time = world.resource::<Time>();
            FLUSH_READS
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push((time.time_scale(), time.paused()));
        });
    }
    let read = (acacia_time_get_scale(), acacia_time_get_paused());
    let set = CLOCK_SETS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .find(|(setter, _, _)| phase == ScriptDispatchPhase::Update && *setter == script)
        .map(|&(_, scale, paused)| (scale, paused));
    let sets = set.map(|(scale, paused)| {
        (
            acacia_time_set_scale(scale),
            acacia_time_set_paused(if paused { FfiBool::TRUE } else { FfiBool::FALSE }),
        )
    });
    SAMPLES.lock().unwrap_or_else(|error| error.into_inner()).push(Sample {
        script,
        phase,
        tick: acacia_time_get_fixed_tick_count(),
        elapsed: acacia_time_get_fixed_elapsed(),
        read,
        sets,
        scale: acacia_time_get_scale(),
        paused: acacia_time_get_paused(),
    });
}

fn samples() -> Vec<Sample> {
    SAMPLES.lock().unwrap_or_else(|error| error.into_inner()).clone()
}

fn update_sample(samples: &[Sample], script: u64) -> Sample {
    samples
        .iter()
        .find(|sample| sample.script == script && sample.phase == ScriptDispatchPhase::Update)
        .cloned()
        .unwrap_or_else(|| panic!("no Update dispatch of script {script} in this frame"))
}

/// An app whose script types run Update in the order given, each declared or
/// world-exclusive, one script each, past the frame that starts them.
fn started_app(types: &[(u64, bool)]) -> App {
    let mut app = app_with_dispatcher();
    let mask = CallbackMask(CallbackMask::CB_START | CallbackMask::CB_UPDATE | CallbackMask::CB_LATE);
    for (order, &(id, declared)) in types.iter().enumerate() {
        let type_id = ScriptTypeId::from_raw_unchecked(id);
        register_type(&mut app, type_id, mask, declared);
        app.world
            .resource_mut::<ScriptTypeMap>()
            .set_execution_order(type_id, i32::try_from(order).unwrap());
        attach(&mut app, type_id, id + 10);
    }
    reconcile_managed_lifecycle_graph(&mut app);
    app.update();
    reset_capture();
    app
}

#[test]
fn a_declared_update_sets_the_clock_that_late_update_and_the_next_frame_run_at() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut app = started_app(&[(1, true)]);

    set_clock_in_update(1, 0.5, true);
    app.update();

    let samples = samples();
    let update = update_sample(&samples, 1);
    assert_eq!(update.sets, Some((StatusCode::Ok, StatusCode::Ok)));
    assert_eq!((update.scale, update.paused), (0.5, true), "the sets read back at once");
    let late = samples
        .iter()
        .find(|sample| sample.phase == ScriptDispatchPhase::LateUpdate)
        .expect("a LateUpdate dispatch");
    assert_eq!((late.scale, late.paused), (0.5, true), "Update's finish applied them");
    assert!(
        CALLS
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .all(|(_, _, world_available)| !world_available),
        "the callbacks ran as declared nodes, with no world access"
    );
    let time = app.world.resource::<Time>();
    assert_eq!((time.time_scale(), time.paused()), (0.5, true));
}

#[test]
fn a_world_exclusive_update_reads_the_set_of_a_declared_one_before_it_and_its_own_set_wins() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut app = started_app(&[(1, true), (2, false)]);

    set_clock_in_update(1, 0.5, false);
    set_clock_in_update(2, 0.0, true);
    app.update();

    let samples = samples();
    let declared = update_sample(&samples, 1);
    assert_eq!(declared.sets, Some((StatusCode::Ok, StatusCode::Ok)));
    let exclusive = update_sample(&samples, 2);
    assert_eq!(exclusive.read, (0.5, false), "the declared set reached Time first");
    assert_eq!(exclusive.sets, Some((StatusCode::Ok, StatusCode::Ok)));
    let time = app.world.resource::<Time>();
    assert_eq!((time.time_scale(), time.paused()), (0.0, true), "the later set wins");
}

#[test]
fn a_declared_update_reads_the_set_of_a_world_exclusive_one_before_it_and_can_set_the_old_value_back() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut app = started_app(&[(1, false), (2, true)]);

    set_clock_in_update(1, 0.25, true);
    set_clock_in_update(2, 1.0, false);
    app.update();

    let samples = samples();
    let declared = update_sample(&samples, 2);
    assert_eq!(
        declared.read,
        (0.25, true),
        "the exclusive set became the phase's snapshot"
    );
    assert_eq!(declared.sets, Some((StatusCode::Ok, StatusCode::Ok)));
    let time = app.world.resource::<Time>();
    assert_eq!(
        (time.time_scale(), time.paused()),
        (1.0, false),
        "setting the scale and pause the phase began with is a set too"
    );
}

#[test]
fn the_commands_a_phase_flushes_read_the_clock_its_declared_callbacks_set() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut app = started_app(&[(1, false), (2, true)]);

    read_clock_at_flush(1);
    set_clock_in_update(2, 0.5, true);
    app.update();

    assert_eq!(
        update_sample(&samples(), 2).sets,
        Some((StatusCode::Ok, StatusCode::Ok))
    );
    let reads = FLUSH_READS.lock().unwrap_or_else(|error| error.into_inner()).clone();
    assert_eq!(reads, [(0.5, true)], "the sets reached Time before the flush");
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
        register_type(&mut app, ScriptTypeId::from_raw_unchecked(id), mask, declared);
        attach(&mut app, ScriptTypeId::from_raw_unchecked(id), id + 10);
    }
    reconcile_managed_lifecycle_graph(&mut app);
    app.update();
    reset_capture();

    app.schedule
        .add_exclusive_system_to_set(Phase::FixedUpdate, NATIVE_SCRIPTS_FIXED_UPDATE_SET, |world| {
            let time = world.resource::<Time>();
            SAMPLES.lock().unwrap_or_else(|error| error.into_inner()).push(Sample {
                script: 4,
                phase: ScriptDispatchPhase::FixedUpdate,
                tick: time.fixed_tick_count(),
                elapsed: time.fixed_elapsed_time(),
                read: (time.time_scale(), time.paused()),
                sets: None,
                scale: time.time_scale(),
                paused: time.paused(),
            });
        });
    install_script_time(&mut app);
    reconcile_managed_lifecycle_graph(&mut app);
    app.world.resource_mut::<acacia_ecs::FixedTimestep>().delta_secs = 0.25;
    rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .unwrap()
        .install(|| app.update());

    let samples = SAMPLES.lock().unwrap_or_else(|error| error.into_inner()).clone();
    for script in 1..=4 {
        let values = samples
            .iter()
            .filter(|sample| sample.script == script && sample.phase == ScriptDispatchPhase::FixedUpdate)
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

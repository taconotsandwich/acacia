use super::fixtures::*;
use super::*;

// ---------------------------------------------------------------------------
// Fatal channel.
// ---------------------------------------------------------------------------

thread_local! {
    static FATAL_UPDATE_COUNT: Cell<u32> = const { Cell::new(0) };
}

/// Update hook that reports an engine-access fatal on every call, mirroring
/// what `ScriptBridge.GuardWithFatalSignal` does when a woven accessor throws
/// `EngineAccessException`.
fn hook_update_reports_fatal(_gc: u64, entity_bits: u64, _dt: f32) {
    FATAL_UPDATE_COUNT.with(|c| c.set(c.get() + 1));
    script_fatal::report(script_fatal::EngineAccessFatal {
        violation: script_fatal::EngineAccessViolation::DeadEntity,
        entity_bits,
        script_type_id: 0,
        message: "test callback reported an engine-access fatal".to_owned(),
    });
}

/// A fatal reported from a script callback must halt dispatch before the next
/// script's callback runs: the managed batch loop stops after the reporting
/// callback (guard signalled a fatal), and the native caller's
/// `bail_if_fatal` panics after the crossing returns. Exactly one callback
/// executes even though two enabled scripts are scheduled -- the charter's
/// "no further callbacks after a fatal report within that dispatch window"
/// guarantee, exercised end-to-end through `script_update`.
#[test]
fn fatal_report_halts_dispatch_before_next_callback() {
    clear_world_ptr();
    reset_counts();
    script_fatal::clear();
    FATAL_UPDATE_COUNT.with(|c| c.set(0));

    let mut world = setup_world_with_dispatcher();
    HOOK_UPDATE.with(|h| h.set(Some(hook_update_reports_fatal)));
    let tid = ScriptTypeId(1);
    register_script_type(
        &mut world,
        tid,
        "FatalTest",
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    let a = world.spawn();
    let b = world.spawn();
    add_script(
        &mut world,
        a,
        tid,
        100,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );
    add_script(
        &mut world,
        b,
        tid,
        101,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        script_update(&mut world, 0.016);
    }));

    assert!(
        result.is_err(),
        "a reported fatal must panic out of the dispatch loop"
    );
    assert_eq!(
        FATAL_UPDATE_COUNT.with(|c| c.get()),
        1,
        "no further script callback runs after a fatal is reported"
    );
    assert!(
        !script_fatal::is_pending(),
        "the panic path consumes the record, leaving the thread-local clean"
    );

    clear_world_ptr();
    script_fatal::clear();
}

/// A fatal reported during the Start pass must panic out BEFORE any script is
/// marked started, matching the per-script path (the marking loop never ran
/// when a fatal bailed dispatch).
#[test]
fn fatal_during_start_leaves_scripts_unstarted() {
    clear_world_ptr();
    reset_counts();
    script_fatal::clear();
    FATAL_UPDATE_COUNT.with(|c| c.set(0));

    fn hook_start_reports_fatal(_gc: u64, entity_bits: u64) {
        script_fatal::report(script_fatal::EngineAccessFatal {
            violation: script_fatal::EngineAccessViolation::DeadEntity,
            entity_bits,
            script_type_id: 0,
            message: "start reported an engine-access fatal".to_owned(),
        });
    }

    let mut world = setup_world_with_dispatcher();
    HOOK_START.with(|h| h.set(Some(hook_start_reports_fatal)));
    let tid = ScriptTypeId(2);
    register_script_type(&mut world, tid, "FatalStart", CallbackMask::ALL);
    let entity = world.spawn();
    add_script(&mut world, entity, tid, 200, CallbackMask::ALL, false, true);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        script_update(&mut world, 0.016);
    }));

    assert!(result.is_err(), "the pending fatal must panic the dispatch");
    assert!(
        !is_script_started(&mut world, entity, tid),
        "a fatal during Start must leave the script unstarted, exactly like the per-script path"
    );

    clear_world_ptr();
    script_fatal::clear();
}

use super::*;

mod lifecycle;

#[test]
fn attach_pending_managed_scripts_retains_failed_pending_fields_for_retry() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static ENTER_CALLS: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        ENTER_CALLS.fetch_add(1, Ordering::SeqCst);
        0
    }
    extern "C" fn fake_free(_ptr: *mut u8) {}

    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: fake_free,
    });
    world.insert_resource(acacia_scripting_core::ScriptTypeMap::new());
    install_test_script_dispatch_scope(&mut world);

    let entity = world.spawn();
    world.register_component::<acacia_script_fields::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_script_fields::PendingScriptFields::default();
    pending.insert_authored_fields("Game.Scripts.Spawned".to_string(), empty_test_authored_fields());
    world.add_component(entity, pending);

    attach_pending_managed_scripts(&mut world);
    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 1);
    assert!(
        world
            .get_component::<acacia_script_fields::PendingScriptFields>(entity)
            .is_some(),
        "failed pending script fields must remain retryable"
    );

    attach_pending_managed_scripts(&mut world);
    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 2);
}
#[test]
fn pending_managed_script_attach_pass_installs_once_and_recurs() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static ENTER_CALLS: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        ENTER_CALLS.fetch_add(1, Ordering::SeqCst);
        0
    }
    extern "C" fn fake_free(_ptr: *mut u8) {}

    ENTER_CALLS.store(0, Ordering::SeqCst);
    let mut app = App::new();
    app.world
        .insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
            enter: fake_enter,
            begin_generation: noop_managed_play_transition,
            begin_exit: noop_managed_play_transition,
            exit: noop_managed_play_transition,
            free: fake_free,
        });
    app.world.insert_resource(acacia_scripting_core::ScriptTypeMap::new());
    install_test_script_dispatch_scope(&mut app.world);

    let entity = app.world.spawn();
    app.world
        .register_component::<acacia_script_fields::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_script_fields::PendingScriptFields::default();
    pending.insert_authored_fields("Game.Scripts.Spawned".to_string(), empty_test_authored_fields());
    app.world.add_component(entity, pending);

    install_pending_script_attach_pass(&mut app);
    install_pending_script_attach_pass(&mut app);

    app.run_once();
    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 1);

    app.update();
    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 2);
}

#[test]
fn attach_pending_managed_scripts_rejects_nonempty_response_with_null_pointer() {
    unsafe extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        out_buf_ptr: *mut *mut u8,
        out_buf_len: *mut i32,
    ) -> i32 {
        // SAFETY: Both out-pointers are valid locals written before returning.
        unsafe {
            out_buf_ptr.write(std::ptr::null_mut());
            out_buf_len.write(32);
        }
        1
    }
    extern "C" fn fake_free(_ptr: *mut u8) {}

    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: fake_free,
    });
    world.insert_resource(acacia_scripting_core::ScriptTypeMap::new());
    world.insert_resource(acacia_scripting_core::ScriptDispatchScope::new(|world, callback| {
        callback(world);
        true
    }));

    let entity = world.spawn();
    world.register_component::<acacia_script_fields::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_script_fields::PendingScriptFields::default();
    pending.insert_authored_fields("Game.Scripts.Spawned".to_string(), empty_test_authored_fields());
    world.add_component(entity, pending);

    acacia_scripting_core::script_fatal::clear();
    let report = attach_pending_managed_scripts_report(&mut world);
    assert!(acacia_scripting_core::script_fatal::take().is_some());
    assert_eq!(report.attempted, 1);
    assert_eq!(report.attached, 0);
    assert_eq!(report.failed, 1);
}

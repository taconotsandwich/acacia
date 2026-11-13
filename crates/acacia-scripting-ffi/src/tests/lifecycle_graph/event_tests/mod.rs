use std::sync::atomic::Ordering;

use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::managed_dispatch::DispatchControlBatch;
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_packet::ScriptDispatchControl;

use super::event_test_support::*;
use super::{
    ManagedLifecycleEventWave, dispatch_lifecycle_event_waves, dispatch_lifecycle_transition,
};

#[test]
fn lifecycle_event_graph_enforces_waves_orders_and_access_modes() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut world = test_world();
    let callbacks = [CallbackMask::CB_AWAKE, CallbackMask::CB_ON_ENABLE];
    register_type(&mut world, 1, -10, &callbacks, true);
    register_type(&mut world, 2, 0, &callbacks, true);
    register_type(&mut world, 3, 0, &callbacks, true);
    register_type(&mut world, 4, 10, &callbacks, false);
    // Types 2 and 3 share an order and run beside each other; type 1 runs alone in its order.
    HOLD_TYPES.store(hold_bits([2, 3]), Ordering::Release);
    let waves = [
        ManagedLifecycleEventWave::new(
            (1..=4)
                .map(|type_id| event(ScriptDispatchControl::Awake, type_id))
                .collect(),
        ),
        ManagedLifecycleEventWave::new(
            (1..=4)
                .map(|type_id| event(ScriptDispatchControl::Enable, type_id))
                .collect(),
        ),
    ];

    rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .expect("test thread pool")
        .install(|| assert!(dispatch_lifecycle_event_waves(&mut world, &waves)));

    let calls = calls();
    assert_order_barriers(&calls, ScriptDispatchControl::Awake);
    assert_order_barriers(&calls, ScriptDispatchControl::Enable);
    let last_awake = calls
        .iter()
        .filter(|call| call.control == ScriptDispatchControl::Awake)
        .map(|call| call.finished)
        .max()
        .expect("awake calls");
    let first_enable = calls
        .iter()
        .filter(|call| call.control == ScriptDispatchControl::Enable)
        .map(|call| call.started)
        .min()
        .expect("enable calls");
    assert!(last_awake < first_enable);
    assert!(
        calls
            .iter()
            .filter(|call| call.script_type_id <= 3)
            .all(|call| !call.world_available)
    );
    assert!(
        calls
            .iter()
            .filter(|call| call.script_type_id == 4)
            .all(|call| call.world_available)
    );
    assert!(MAX_ACTIVE.load(Ordering::Acquire) >= 2);
}

#[test]
fn disable_and_destroy_ignore_declared_access_and_remain_serial_fallback() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut world = test_world();
    let callbacks = [CallbackMask::CB_ON_DISABLE, CallbackMask::CB_DESTROY];
    register_type(&mut world, 1, 0, &callbacks, true);
    register_type(&mut world, 2, 0, &callbacks, true);
    let waves = [
        ManagedLifecycleEventWave::new(
            (1..=2)
                .map(|type_id| event(ScriptDispatchControl::Disable, type_id))
                .collect(),
        ),
        ManagedLifecycleEventWave::new(
            (1..=2)
                .map(|type_id| event(ScriptDispatchControl::Destroy, type_id))
                .collect(),
        ),
    ];

    rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .expect("test thread pool")
        .install(|| assert!(dispatch_lifecycle_event_waves(&mut world, &waves)));

    let calls = calls();
    assert!(calls.iter().all(|call| call.world_available));
    assert_eq!(MAX_ACTIVE.load(Ordering::Acquire), 1);
    let last_disable = calls
        .iter()
        .filter(|call| call.control == ScriptDispatchControl::Disable)
        .map(|call| call.finished)
        .max()
        .expect("disable calls");
    let first_destroy = calls
        .iter()
        .filter(|call| call.control == ScriptDispatchControl::Destroy)
        .map(|call| call.started)
        .min()
        .expect("destroy calls");
    assert!(last_disable < first_destroy);
}

#[test]
fn fallback_barrier_refreshes_epoch_for_later_declared_event() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut world = test_world();
    register_type(&mut world, 1, -1, &[CallbackMask::CB_AWAKE], false);
    register_type(&mut world, 2, 1, &[CallbackMask::CB_AWAKE], true);
    ADVANCE_FALLBACK_EPOCH.store(true, Ordering::Release);
    let waves = [ManagedLifecycleEventWave::new(vec![
        event(ScriptDispatchControl::Awake, 1),
        event(ScriptDispatchControl::Awake, 2),
    ])];

    assert!(dispatch_lifecycle_event_waves(&mut world, &waves));

    let calls = calls();
    let fallback = calls.iter().find(|call| call.script_type_id == 1).unwrap();
    let declared = calls.iter().find(|call| call.script_type_id == 2).unwrap();
    assert!(fallback.world_available);
    assert!(!declared.world_available);
    assert!(fallback.finished < declared.started);
    assert!(declared.storage_epoch > fallback.storage_epoch);
}

#[test]
fn active_dispatch_defers_leading_controls_when_event_waves_are_empty() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut world = test_world();
    REENTER_ATTACHMENT.store(true, Ordering::Release);
    world_ptr::enter_world(&mut world, |scope| {
        scope.with_mut(|world| {
            assert!(dispatch_lifecycle_transition(
                world,
                vec![DispatchControlBatch::Attachments {
                    entries: vec![attachment_entry(101)],
                }],
                &[],
            ));
        });

        let calls = calls();
        assert!(NESTED_DEFERRED.load(Ordering::Acquire));
        assert_eq!(MAX_ACTIVE.load(Ordering::Acquire), 1);
        assert_eq!(
            calls
                .iter()
                .map(|call| call.attachment_identity)
                .collect::<Vec<_>>(),
            vec![101, 202]
        );
    })
    .expect("no world is bound");
}

#[test]
fn lifecycle_transition_flushes_callback_world_commands_before_returning() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut world = test_world();
    register_type(&mut world, 1, 0, &[CallbackMask::CB_AWAKE], false);
    QUEUE_WORLD_COMMAND.store(true, Ordering::Release);
    let waves = [ManagedLifecycleEventWave::new(vec![event(
        ScriptDispatchControl::Awake,
        1,
    )])];

    assert!(dispatch_lifecycle_event_waves(&mut world, &waves));

    assert!(world.get_resource::<LifecycleCommandApplied>().is_some());
}

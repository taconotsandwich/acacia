use super::support::*;

thread_local! {
    static TEARDOWN_VICTIM: Cell<Option<FfiEntity>> = const { Cell::new(None) };
    static REENTRANT_DESTROY_COUNT: Cell<u32> = const { Cell::new(0) };
    static TEARDOWN_LOOKUP_TARGET: Cell<Option<FfiEntity>> = const { Cell::new(None) };
    static TEARDOWN_LOOKUP_STATUS: Cell<Option<StatusCode>> = const { Cell::new(None) };
    static TEARDOWN_LOOKUP_HANDLES: RefCell<Option<Vec<u64>>> = const { RefCell::new(None) };
}

/// `on_destroy` mock that despawns another entity (a structural mutation from
/// inside teardown) exactly once, to exercise the deferred-and-flush rule.
fn mock_destroy_despawns_victim(_gc: u64, _e: u64) {
    REENTRANT_DESTROY_COUNT.with(|c| c.set(c.get() + 1));
    if let Some(victim) = TEARDOWN_VICTIM.with(|v| v.take()) {
        // Inside the observer's deferred window this is recorded as a command
        // and applied after the current teardown returns, so it cannot corrupt
        // the in-progress despawn's iteration.
        assert_eq!(
            acacia_entity_destroy(victim),
            StatusCode::Ok,
            "OnDestroy despawn of another entity must be accepted"
        );
    } else if let Some(target) = TEARDOWN_LOOKUP_TARGET.with(|value| value.take()) {
        let (status, handles) = collect_handles(target);
        TEARDOWN_LOOKUP_STATUS.with(|value| value.set(Some(status)));
        TEARDOWN_LOOKUP_HANDLES.with(|value| *value.borrow_mut() = Some(handles));
    }
}

fn mock_second_destroy_looks_up_entity(_gc: u64, _e: u64) {
    let count = REENTRANT_DESTROY_COUNT.with(|value| {
        let count = value.get() + 1;
        value.set(count);
        count
    });
    if count != 2 {
        return;
    }
    let target = TEARDOWN_LOOKUP_TARGET
        .with(|value| value.take())
        .expect("lookup target");
    let (status, handles) = collect_handles(target);
    TEARDOWN_LOOKUP_STATUS.with(|value| value.set(Some(status)));
    TEARDOWN_LOOKUP_HANDLES.with(|value| *value.borrow_mut() = Some(handles));
}

#[test]
fn timer_teardown_nested_destroy_cannot_lookup_destroyed_source() {
    reset_lifecycle_counts();
    REENTRANT_DESTROY_COUNT.with(|c| c.set(0));
    TEARDOWN_VICTIM.with(|v| v.set(None));
    TEARDOWN_LOOKUP_TARGET.with(|value| value.set(None));
    TEARDOWN_LOOKUP_STATUS.with(|value| value.set(None));
    TEARDOWN_LOOKUP_HANDLES.with(|value| *value.borrow_mut() = None);

    let mut world = setup_world_with_lifecycle();
    DESTROY_HOOK.with(|hook| hook.set(Some(mock_destroy_despawns_victim)));
    let (a, b) = enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let a = acacia_entity_create();
        let b = acacia_entity_create();
        acacia_script_attach(a, TYPE_ID, GC_HANDLE);
        acacia_script_attach(b, TYPE_ID, FfiGCHandle(0xBEEF));
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<crate::systems::ScriptDispatchIndex>()
                    .len(),
                2
            );
        });

        // A's OnDestroy will despawn B.
        TEARDOWN_VICTIM.with(|v| v.set(Some(b)));
        TEARDOWN_LOOKUP_TARGET.with(|value| value.set(Some(a)));

        assert_eq!(acacia_entity_destroy_deferred(a, 1.0), StatusCode::Ok);

        (a, b)
    })
    .expect("no world is bound");
    world.tick_delayed_destroys(1.0);

    assert!(
        !world.is_alive(acacia_core::Entity::from(a)),
        "A despawned on timer"
    );
    assert!(
        !world.is_alive(acacia_core::Entity::from(b)),
        "B despawned by A's OnDestroy (deferred, then flushed after teardown)"
    );
    assert_eq!(
        REENTRANT_DESTROY_COUNT.with(|c| c.get()),
        2,
        "teardown must fire for A and, without being skipped, for the entity A destroyed"
    );
    assert_eq!(
        TEARDOWN_LOOKUP_HANDLES.with(|value| value.borrow().clone()),
        Some(Vec::new()),
        "B's nested teardown must not observe A's retired managed handle"
    );
    assert_eq!(TEARDOWN_LOOKUP_STATUS.with(Cell::get), Some(StatusCode::Ok));
    assert!(
        world
            .resource::<crate::systems::ScriptDispatchIndex>()
            .is_empty()
    );
}

#[test]
fn later_destroy_callback_cannot_lookup_retiring_sibling_handle() {
    reset_lifecycle_counts();
    REENTRANT_DESTROY_COUNT.with(|value| value.set(0));
    TEARDOWN_LOOKUP_TARGET.with(|value| value.set(None));
    TEARDOWN_LOOKUP_STATUS.with(|value| value.set(None));
    TEARDOWN_LOOKUP_HANDLES.with(|value| *value.borrow_mut() = None);

    let mut world = setup_world_with_lifecycle();
    DESTROY_HOOK.with(|hook| hook.set(Some(mock_second_destroy_looks_up_entity)));
    enter_world(&mut world, |scope| {
        const TYPE_A: FfiScriptTypeId = FfiScriptTypeId(52);
        const TYPE_B: FfiScriptTypeId = FfiScriptTypeId(53);
        assert_eq!(register_named_type(TYPE_A, "RetiringA"), StatusCode::Ok);
        assert_eq!(register_named_type(TYPE_B, "RetiringB"), StatusCode::Ok);
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_A, FfiGCHandle(0xA11CE)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_script_attach(entity, TYPE_B, FfiGCHandle(0xB0B)),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<crate::systems::ScriptDispatchIndex>()
                    .len(),
                2
            );
        });
        TEARDOWN_LOOKUP_TARGET.with(|value| value.set(Some(entity)));

        assert_eq!(acacia_entity_destroy_deferred(entity, 1.0), StatusCode::Ok);
    })
    .expect("no world is bound");
    world.tick_delayed_destroys(1.0);
    assert_eq!(REENTRANT_DESTROY_COUNT.with(|value| value.get()), 2);
    assert_eq!(TEARDOWN_LOOKUP_STATUS.with(Cell::get), Some(StatusCode::Ok));
    assert_eq!(
        TEARDOWN_LOOKUP_HANDLES.with(|value| value.borrow().clone()),
        Some(Vec::new())
    );
    assert!(
        world
            .resource::<crate::systems::ScriptDispatchIndex>()
            .is_empty()
    );
}

#[test]
fn reentrant_same_entity_destroy_notifies_managed_once() {
    reset_lifecycle_counts();
    REENTRANT_DESTROY_COUNT.with(|count| count.set(0));
    TEARDOWN_VICTIM.with(|victim| victim.set(None));
    TEARDOWN_LOOKUP_TARGET.with(|value| value.set(None));
    TEARDOWN_LOOKUP_STATUS.with(|value| value.set(None));
    TEARDOWN_LOOKUP_HANDLES.with(|value| *value.borrow_mut() = None);

    let mut world = setup_world_with_lifecycle();
    DESTROY_HOOK.with(|hook| hook.set(Some(mock_destroy_despawns_victim)));
    let entity = enter_world(&mut world, |_| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        reset_lifecycle_counts();
        TEARDOWN_VICTIM.with(|victim| victim.set(Some(entity)));

        assert_eq!(acacia_entity_destroy_deferred(entity, 1.0), StatusCode::Ok);
        entity
    })
    .expect("no world is bound");
    world.tick_delayed_destroys(1.0);

    assert_eq!(REENTRANT_DESTROY_COUNT.with(|count| count.get()), 1);
    assert_eq!(destroyed_entities(), vec![entity.0]);
    assert!(!world.is_alive(acacia_core::Entity::from(entity)));
}

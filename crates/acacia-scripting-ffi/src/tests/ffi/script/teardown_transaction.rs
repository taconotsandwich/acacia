use super::support::*;

thread_local! {
    static TEARDOWN_VICTIM: Cell<Option<FfiEntity>> = const { Cell::new(None) };
    static TEARDOWN_SOURCE: Cell<Option<FfiEntity>> = const { Cell::new(None) };
    static REENTRANT_DESTROY_COUNT: Cell<u32> = const { Cell::new(0) };
    static TEARDOWN_REENTRY_STATUS: Cell<Option<StatusCode>> = const { Cell::new(None) };
    static SELF_DESTROY_STATUSES: RefCell<Vec<StatusCode>> = const { RefCell::new(Vec::new()) };
}

fn reset_transactional_teardown() {
    TEARDOWN_VICTIM.with(|value| value.set(None));
    TEARDOWN_SOURCE.with(|value| value.set(None));
    REENTRANT_DESTROY_COUNT.with(|value| value.set(0));
    TEARDOWN_REENTRY_STATUS.with(|value| value.set(None));
    SELF_DESTROY_STATUSES.with(|statuses| statuses.borrow_mut().clear());
}

fn mock_sibling_destroy_reenters_source(_gc: u64, _entity_bits: u64) {
    let count = REENTRANT_DESTROY_COUNT.with(|value| {
        let count = value.get() + 1;
        value.set(count);
        count
    });
    match count {
        1 => {
            let victim = TEARDOWN_VICTIM
                .with(|value| value.take())
                .expect("teardown victim");
            assert_eq!(acacia_entity_destroy(victim), StatusCode::Ok);
        }
        2 => {
            let source = TEARDOWN_SOURCE
                .with(|value| value.take())
                .expect("teardown source");
            TEARDOWN_REENTRY_STATUS.with(|value| value.set(Some(acacia_entity_destroy(source))));
        }
        _ => panic!("reentrant source destroy scheduled duplicate teardown"),
    }
}

fn mock_destroy_reenters_all_destroy_apis(gc: u64, entity_bits: u64) {
    mock_destroy(gc, entity_bits);
    REENTRANT_DESTROY_COUNT.with(|count| count.set(count.get() + 1));
    let entity = FfiEntity(entity_bits);
    let mut entity_batch_status = [StatusCode::InvalidArgument];
    let mut node_batch_status = [StatusCode::InvalidArgument];
    let statuses = [
        crate::ffi::node::acacia_node_destroy(entity),
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity),
        // SAFETY: `&entity` is a live `FfiEntity` local, one readable value for `count` 1, and
        // `entity_batch_status` is a live one-element `StatusCode` array on this frame, the `count`
        // writable slots the `# Safety` contract requires; neither escapes the call.
        unsafe {
            acacia_scripting_core::ffi::entity::acacia_entity_destroy_batch(
                &entity,
                entity_batch_status.as_mut_ptr(),
                1,
            )
        },
        entity_batch_status[0],
        // SAFETY: `&entity` is a live `FfiEntity` local, one readable value for `count` 1, and
        // `node_batch_status` is a live one-element `StatusCode` array on this frame, the `count`
        // writable slots the `# Safety` contract requires; neither escapes the call.
        unsafe {
            crate::ffi::node::acacia_node_destroy_batch(&entity, node_batch_status.as_mut_ptr(), 1)
        },
        node_batch_status[0],
    ];
    SELF_DESTROY_STATUSES.with(|stored| stored.borrow_mut().extend(statuses));
}

unsafe extern "C" fn reject_teardown_dispatch(_packet_ptr: *mut u8, _packet_len: u32) -> u32 {
    u32::from(PacketStatus::InvalidPacket)
}

#[test]
fn deferred_sibling_teardown_cannot_requeue_retiring_source() {
    reset_lifecycle_counts();
    reset_transactional_teardown();

    let mut world = setup_world_with_lifecycle();
    DESTROY_HOOK.with(|hook| hook.set(Some(mock_sibling_destroy_reenters_source)));
    let (sibling, source) = enter_world(&mut world, |_| {
        register_type(TYPE_ID);
        let source = acacia_entity_create();
        let sibling = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(source, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_script_attach(sibling, TYPE_ID, FfiGCHandle(0xBEEF)),
            StatusCode::Ok
        );
        reset_lifecycle_counts();
        TEARDOWN_VICTIM.with(|value| value.set(Some(sibling)));
        TEARDOWN_SOURCE.with(|value| value.set(Some(source)));

        assert_eq!(acacia_entity_destroy_deferred(source, 1.0), StatusCode::Ok);
        (sibling, source)
    })
    .expect("no world is bound");
    world.tick_delayed_destroys(1.0);

    assert_eq!(REENTRANT_DESTROY_COUNT.with(Cell::get), 2);
    assert_eq!(
        TEARDOWN_REENTRY_STATUS.with(Cell::get),
        Some(StatusCode::Ok)
    );
    assert!(!world.is_alive(acacia_core::Entity::from(source)));
    assert!(!world.is_alive(acacia_core::Entity::from(sibling)));
    let notifications = destroyed_entities();
    assert_eq!(notifications.len(), 2);
    assert_eq!(
        notifications
            .iter()
            .filter(|&&entity_bits| entity_bits == source.0)
            .count(),
        1
    );
    assert_eq!(
        notifications
            .iter()
            .filter(|&&entity_bits| entity_bits == sibling.0)
            .count(),
        1
    );
}

#[test]
fn node_destroy_reentry_is_idempotent_across_scalar_and_batch_apis() {
    reset_lifecycle_counts();
    reset_transactional_teardown();

    let mut world = setup_world_with_lifecycle();
    DESTROY_HOOK.with(|hook| hook.set(Some(mock_destroy_reenters_all_destroy_apis)));
    let (entity, node) = enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let node =
            scope.with_mut(|world| acacia_node::create_node(world, acacia_node::NodeDimension::D3));
        let entity = FfiEntity::from(node);
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        reset_lifecycle_counts();
        reset_transactional_teardown();

        (entity, node)
    })
    .expect("no world is bound");
    assert!(crate::systems::run_script_dispatch_scope(
        &mut world,
        |world| {
            assert_eq!(
                cross_world(world, || crate::ffi::node::acacia_node_destroy(entity)),
                StatusCode::Ok
            );
        }
    ));

    assert_eq!(REENTRANT_DESTROY_COUNT.with(Cell::get), 1);
    assert_eq!(DESTROY_COUNT.with(Cell::get), 1);
    assert_eq!(destroyed_entities(), vec![entity.0]);
    assert_eq!(
        SELF_DESTROY_STATUSES.with(|statuses| statuses.borrow().clone()),
        vec![StatusCode::Ok; 6]
    );
    assert!(!world.is_alive(node));
    enter_world(&mut world, |_| {
        assert_eq!(
            crate::ffi::node::acacia_node_destroy(entity),
            StatusCode::EntityDead
        );
        assert_eq!(
            acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
}

#[test]
fn rejected_teardown_unmarks_entity_for_retry() {
    reset_lifecycle_counts();
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(reject_teardown_dispatch),
    });
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(acacia_scripting_core::managed_dispatch::ManagedDispatchState::default());
    world.insert_resource(acacia_scripting_core::ScriptDispatchScope::new(
        crate::systems::run_script_dispatch_scope_dyn,
    ));
    crate::systems::install_script_teardown_observer(&mut world);
    let entity = world.spawn();

    let rejected = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        world.despawn(entity);
    }));

    assert!(rejected.is_err());
    assert!(world.is_alive(entity));
    assert!(!crate::systems::is_entity_retiring(&world, entity));
    acacia_scripting_core::managed_dispatch::reset_managed_dispatch_after_play_exit(&mut world);
    world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(mock_lifecycle_dispatch_packet),
    });
    reset_lifecycle_counts();

    assert!(world.despawn(entity));
    assert!(!world.is_alive(entity));
    assert_eq!(destroyed_entities(), vec![FfiEntity::from(entity).0]);
    assert!(!crate::systems::is_entity_retiring(&world, entity));
}

#[test]
fn different_world_dispatch_rejection_keeps_entity_retryable() {
    reset_lifecycle_counts();
    let mut world_b = setup_world_with_lifecycle();
    let entity = enter_world(&mut world_b, |_| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        reset_lifecycle_counts();
        entity
    })
    .expect("no world is bound");

    let mut world_a = World::new();
    let rejected = enter_world(&mut world_a, |_| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            world_b.despawn(acacia_core::Entity::from(entity));
        }))
    })
    .expect("no world is bound");

    assert!(rejected.is_err());
    assert!(world_b.is_alive(acacia_core::Entity::from(entity)));
    assert_eq!(DISABLE_COUNT.with(Cell::get), 0);
    assert_eq!(DESTROY_COUNT.with(Cell::get), 0);

    assert!(world_b.despawn(acacia_core::Entity::from(entity)));
    assert!(!world_b.is_alive(acacia_core::Entity::from(entity)));
    assert_eq!(DISABLE_COUNT.with(Cell::get), 1);
    assert_eq!(DESTROY_COUNT.with(Cell::get), 1);
    assert_eq!(destroyed_entities(), vec![entity.0]);
}

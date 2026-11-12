use super::support::*;

#[test]
fn scriptless_despawn_notifies_managed_once() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    let entity = world.spawn();
    let entity_bits = FfiEntity::from(entity).0;

    assert!(world.despawn(entity));

    assert_eq!(destroyed_entities(), vec![entity_bits]);
    assert_eq!(DESTROY_COUNT.with(|count| count.get()), 0);
}

#[test]
fn despawn_without_destroy_callback_still_releases_script_and_notifies_managed_once() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |_| {
        assert_eq!(
            register_default_type_with_callback_mask(TYPE_ID, CallbackMask::CB_ON_DISABLE),
            StatusCode::Ok
        );
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        reset_lifecycle_counts();

        assert_eq!(acacia_entity_destroy(entity), StatusCode::Ok);

        assert_eq!(DESTROY_COUNT.with(|count| count.get()), 1);
        assert_eq!(destroyed_entities(), vec![entity.0]);
    })
    .expect("no world is bound");
}

#[test]
fn immediate_despawn_fires_script_teardown() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        reset_lifecycle_counts();

        let status = acacia_entity_destroy(entity);
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            DISABLE_COUNT.with(|c| c.get()),
            1,
            "on_disable must fire on immediate despawn of an enabled script"
        );
        assert_eq!(
            DESTROY_COUNT.with(|c| c.get()),
            1,
            "on_destroy must fire on immediate despawn"
        );
        scope.with_mut(|world| assert!(!world.is_alive(acacia_core::Entity::from(entity))));
        assert_eq!(destroyed_entities(), vec![entity.0]);
    })
    .expect("no world is bound");
}

#[test]
fn deferred_despawn_fires_script_teardown_at_flush() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    let entity = enter_world(&mut world, |_| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        reset_lifecycle_counts();

        script_commands::enter_deferred();
        let status = acacia_entity_destroy(entity);
        script_commands::exit_deferred();
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            DESTROY_COUNT.with(|c| c.get()),
            0,
            "teardown must not fire until the command buffer is flushed"
        );

        // The flush runs post-dispatch with the world pointer cleared; teardown must
        // still fire because it operates on `&mut World` directly.
        entity
    })
    .expect("no world is bound");
    script_commands::flush_core_commands(&mut world);

    assert_eq!(
        DISABLE_COUNT.with(|c| c.get()),
        1,
        "on_disable must fire at flush for an enabled script"
    );
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        1,
        "on_destroy must fire at flush for a deferred despawn"
    );
    assert!(!world.is_alive(acacia_core::Entity::from(entity)));
}

#[test]
fn node_destroy_fires_teardown_for_whole_subtree() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let parent =
            scope.with_mut(|world| acacia_node::create_node(world, acacia_node::NodeDimension::D3));
        let child =
            scope.with_mut(|world| acacia_node::create_node(world, acacia_node::NodeDimension::D3));
        scope.with_mut(|world| world.set_parent(child, parent));

        assert_eq!(
            acacia_script_attach(FfiEntity::from(parent), TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_script_attach(FfiEntity::from(child), TYPE_ID, FfiGCHandle(0xBEEF)),
            StatusCode::Ok
        );
        reset_lifecycle_counts();

        let status = acacia_node_destroy(FfiEntity::from(parent));
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            DESTROY_COUNT.with(|c| c.get()),
            2,
            "on_destroy must fire for every script in the despawned subtree"
        );
        assert_eq!(
            DISABLE_COUNT.with(|c| c.get()),
            2,
            "on_disable must fire for every enabled script in the subtree"
        );
        scope.with_mut(|world| assert!(!world.is_alive(parent), "parent must be despawned"));
        scope.with_mut(|world| assert!(!world.is_alive(child), "child must be despawned"));
        let notifications = destroyed_entities();
        assert_eq!(notifications.len(), 2);
        assert!(notifications.contains(&FfiEntity::from(parent).0));
        assert!(notifications.contains(&FfiEntity::from(child).0));
    })
    .expect("no world is bound");
}

#[test]
fn despawn_after_detach_does_not_double_fire_teardown() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        reset_lifecycle_counts();

        // Detach fires teardown once and removes the managed store entry.
        assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
        assert_eq!(DESTROY_COUNT.with(|c| c.get()), 1);
        scope.with_mut(|world| assert!(world.is_alive(acacia_core::Entity::from(entity))));

        // Despawning the now-scriptless (but still alive) entity must NOT fire
        // teardown a second time.
        assert_eq!(acacia_entity_destroy(entity), StatusCode::Ok);
        assert_eq!(
            DESTROY_COUNT.with(|c| c.get()),
            1,
            "despawn after detach must not double-fire on_destroy"
        );
        scope.with_mut(|world| assert!(!world.is_alive(acacia_core::Entity::from(entity))));
    })
    .expect("no world is bound");
}

// --- Timer-delayed despawn teardown tests ---
//
// These exercise the path the per-site FFI teardown calls could never reach:
// `*_destroy_deferred(delay > 0)` enqueues into the ECS delayed-destroy list,
// which is drained by `World::tick_delayed_destroys` inside the schedule with no
// script dispatch context installed. Teardown must fire there via the despawn
// observer. The timer is driven with the world pointer cleared, matching the
// real schedule.

#[test]
fn timer_delayed_scriptless_destroy_notifies_managed_once() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    let entity = enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        assert_eq!(acacia_entity_destroy_deferred(entity, 1.0), StatusCode::Ok);
        assert!(destroyed_entities().is_empty());

        entity
    })
    .expect("no world is bound");
    world.tick_delayed_destroys(1.0);

    assert!(!world.is_alive(acacia_core::Entity::from(entity)));
    assert_eq!(destroyed_entities(), vec![entity.0]);
    assert_eq!(DESTROY_COUNT.with(|count| count.get()), 0);
}

#[test]
fn timer_delayed_entity_destroy_fires_teardown_once() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    let entity = enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        reset_lifecycle_counts();

        assert_eq!(acacia_entity_destroy_deferred(entity, 1.0), StatusCode::Ok);
        assert_eq!(
            DESTROY_COUNT.with(|c| c.get()),
            0,
            "scheduling a delayed destroy must not fire teardown yet"
        );
        scope.with_mut(|world| assert!(world.is_alive(acacia_core::Entity::from(entity))));

        // Drive the timer as the schedule does: no world pointer installed.
        entity
    })
    .expect("no world is bound");
    world.tick_delayed_destroys(0.5);
    assert!(
        world.is_alive(acacia_core::Entity::from(entity)),
        "timer has not elapsed"
    );
    assert_eq!(DESTROY_COUNT.with(|c| c.get()), 0);

    world.tick_delayed_destroys(0.6);
    assert!(
        !world.is_alive(acacia_core::Entity::from(entity)),
        "timer elapsed -> entity despawned"
    );
    // Teardown found the still-attached managed entry, so it necessarily ran before
    // the entity's storage was removed.
    assert_eq!(
        DISABLE_COUNT.with(|c| c.get()),
        1,
        "on_disable must fire once on timer expiry"
    );
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        1,
        "on_destroy must fire exactly once on timer expiry"
    );
    assert_eq!(destroyed_entities(), vec![entity.0]);
}

#[test]
fn timer_delayed_node_destroy_fires_teardown_once() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    let node = enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let node =
            scope.with_mut(|world| acacia_node::create_node(world, acacia_node::NodeDimension::D3));
        assert_eq!(
            acacia_script_attach(FfiEntity::from(node), TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        reset_lifecycle_counts();

        assert_eq!(
            acacia_node_destroy_deferred(FfiEntity::from(node), 1.0),
            StatusCode::Ok
        );
        assert_eq!(DESTROY_COUNT.with(|c| c.get()), 0);
        scope.with_mut(|world| assert!(world.is_alive(node)));

        node
    })
    .expect("no world is bound");
    world.tick_delayed_destroys(1.0);

    assert!(!world.is_alive(node), "timer elapsed -> node despawned");
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        1,
        "on_destroy must fire exactly once on the timer path"
    );
    assert_eq!(DISABLE_COUNT.with(|c| c.get()), 1);
    assert_eq!(destroyed_entities(), vec![FfiEntity::from(node).0]);
}

#[test]
fn timer_delayed_node_destroy_fires_teardown_for_subtree() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    let (child, parent) = enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let parent =
            scope.with_mut(|world| acacia_node::create_node(world, acacia_node::NodeDimension::D3));
        let child =
            scope.with_mut(|world| acacia_node::create_node(world, acacia_node::NodeDimension::D3));
        scope.with_mut(|world| world.set_parent(child, parent));
        assert_eq!(
            acacia_script_attach(FfiEntity::from(parent), TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_script_attach(FfiEntity::from(child), TYPE_ID, FfiGCHandle(0xBEEF)),
            StatusCode::Ok
        );
        reset_lifecycle_counts();

        // A delayed node destroy enqueues the whole current subtree; each node is
        // despawned individually by the tick and each fires the observer.
        assert_eq!(
            acacia_node_destroy_deferred(FfiEntity::from(parent), 1.0),
            StatusCode::Ok
        );
        (child, parent)
    })
    .expect("no world is bound");
    world.tick_delayed_destroys(1.0);

    assert!(!world.is_alive(parent), "parent despawned on timer");
    assert!(!world.is_alive(child), "child despawned on timer");
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        2,
        "on_destroy must fire for every node in the delayed subtree"
    );
    assert_eq!(DISABLE_COUNT.with(|c| c.get()), 2);
    let notifications = destroyed_entities();
    assert_eq!(notifications.len(), 2);
    assert!(notifications.contains(&FfiEntity::from(parent).0));
    assert!(notifications.contains(&FfiEntity::from(child).0));
}

#[test]
fn node_destroy_recursive_destroys_children() {
    let mut world = setup_node_world();
    let root = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(child, root);
    let status = enter_world(&mut world, |_| acacia_node_destroy(FfiEntity::from(root)))
        .expect("no world is bound");

    assert_eq!(status, StatusCode::Ok);
    assert!(!world.is_alive(root));
    assert!(!world.is_alive(child));
}

#[test]
fn node_destroy_defers_recursive_despawn_during_script_dispatch() {
    let mut world = setup_node_world();
    let root = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(child, root);
    enter_world(&mut world, |scope| {
        script_commands::enter_deferred();
        let status = acacia_node_destroy(FfiEntity::from(root));

        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| assert!(world.is_alive(root)));
        scope.with_mut(|world| assert!(world.is_alive(child)));

        script_commands::exit_deferred();
    })
    .expect("no world is bound");
    script_commands::flush_core_commands(&mut world);

    assert!(!world.is_alive(root));
    assert!(!world.is_alive(child));
}

#[test]
fn node_destroy_rejects_raw_entity() {
    let mut world = setup_node_world();
    let raw = world.spawn();
    let status = enter_world(&mut world, |_| acacia_node_destroy(FfiEntity::from(raw)))
        .expect("no world is bound");

    assert_eq!(status, StatusCode::InvalidArgument);
    assert!(world.is_alive(raw));
}

#[test]
fn node_destroy_rejects_loaded_root() {
    let mut world = setup_node_world();
    let (root, _child, _node_id) = add_loaded_graph(&mut world);
    let status = enter_world(&mut world, |_| acacia_node_destroy(root)).expect("no world is bound");

    assert_eq!(status, StatusCode::InvalidArgument);
    assert!(world.is_alive(acacia_core::Entity::from(root)));
}

#[test]
fn node_destroy_batch_recursively_destroys_nodes() {
    let mut world = setup_node_world();
    let first = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let first_child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let second = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(first_child, first);
    let (status, statuses) = enter_world(&mut world, |_| {
        let entities = [FfiEntity::from(first), FfiEntity::from(second)];
        let mut statuses = [StatusCode::InternalError; 2];
        // SAFETY: both arrays hold 2 live elements.
        let status =
            unsafe { acacia_node_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), 2) };
        (status, statuses)
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(statuses, [StatusCode::Ok, StatusCode::Ok]);
    assert!(!world.is_alive(first));
    assert!(!world.is_alive(first_child));
    assert!(!world.is_alive(second));
}

#[test]
fn node_destroy_batch_defers_recursive_despawns_during_script_dispatch() {
    let mut world = setup_node_world();
    let first = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let first_child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let second = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let second_child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(first_child, first);
    world.set_parent(second_child, second);
    enter_world(&mut world, |scope| {
        let entities = [FfiEntity::from(first), FfiEntity::from(second)];
        let mut statuses = [StatusCode::InternalError; 2];
        script_commands::enter_deferred();
        // SAFETY: both arrays hold `entities.len()` live elements.
        let status = unsafe {
            acacia_node_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), entities.len())
        };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(statuses, [StatusCode::Ok, StatusCode::Ok]);
        scope.with_mut(|world| assert!(world.is_alive(first)));
        scope.with_mut(|world| assert!(world.is_alive(first_child)));
        scope.with_mut(|world| assert!(world.is_alive(second)));
        scope.with_mut(|world| assert!(world.is_alive(second_child)));

        script_commands::exit_deferred();
    })
    .expect("no world is bound");
    script_commands::flush_core_commands(&mut world);

    assert!(!world.is_alive(first));
    assert!(!world.is_alive(first_child));
    assert!(!world.is_alive(second));
    assert!(!world.is_alive(second_child));
}

#[test]
fn node_destroy_batch_reports_partial_statuses() {
    let mut world = setup_node_world();
    let node = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let raw = world.spawn();
    let dead = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.despawn(dead);
    let (loaded_root, _child, _node_id) = add_loaded_graph(&mut world);
    let (status, statuses) = enter_world(&mut world, |_| {
        let entities = [
            FfiEntity::from(node),
            FfiEntity::from(raw),
            FfiEntity::from(dead),
            loaded_root,
        ];
        let mut statuses = [StatusCode::Ok; 4];
        // SAFETY: both arrays hold `entities.len()` live elements.
        let status = unsafe {
            acacia_node_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), entities.len())
        };
        (status, statuses)
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(
        statuses,
        [
            StatusCode::Ok,
            StatusCode::InvalidArgument,
            StatusCode::EntityDead,
            StatusCode::InvalidArgument,
        ]
    );
    assert!(!world.is_alive(node));
    assert!(world.is_alive(raw));
    assert!(world.is_alive(acacia_core::Entity::from(loaded_root)));
}

#[test]
fn node_destroy_batch_validates_pointer_and_world() {
    // SAFETY: a count of 0 reads and writes nothing.
    let empty = unsafe { acacia_node_destroy_batch(std::ptr::null(), std::ptr::null_mut(), 0) };
    assert_eq!(empty, StatusCode::Ok);
    let mut statuses = [StatusCode::Ok];
    // SAFETY: the export rejects the null `entities` before touching `statuses`.
    let null = unsafe { acacia_node_destroy_batch(std::ptr::null(), statuses.as_mut_ptr(), 1) };
    assert_eq!(null, StatusCode::InvalidArgument);
    let entities = [FfiEntity(1)];
    // SAFETY: both arrays hold 1 live element.
    let no_world =
        unsafe { acacia_node_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), 1) };
    assert_eq!(no_world, StatusCode::InternalError);
    assert_eq!(statuses[0], StatusCode::InvalidArgument);
}

#[test]
fn node_destroy_deferred_schedules_current_subtree() {
    let mut world = setup_node_world();
    let root = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(child, root);
    enter_world(&mut world, |scope| {
        let status = acacia_node_destroy_deferred(FfiEntity::from(root), 0.25);
        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| assert!(world.is_alive(root)));
        scope.with_mut(|world| assert!(world.is_alive(child)));

        scope.with_mut(|world| world.tick_delayed_destroys(0.25));
    })
    .expect("no world is bound");

    assert!(!world.is_alive(root));
    assert!(!world.is_alive(child));
}

#[test]
fn zero_delay_node_destroy_defers_subtree_during_script_dispatch() {
    let mut world = setup_node_world();
    let root = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(child, root);
    enter_world(&mut world, |scope| {
        script_commands::enter_deferred();
        let status = acacia_node_destroy_deferred(FfiEntity::from(root), 0.0);

        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| assert!(world.is_alive(root)));
        scope.with_mut(|world| assert!(world.is_alive(child)));

        script_commands::exit_deferred();
    })
    .expect("no world is bound");
    script_commands::flush_core_commands(&mut world);

    assert!(!world.is_alive(root));
    assert!(!world.is_alive(child));
}

#[test]
fn node_destroy_deferred_rejects_invalid_delay_before_world_access() {
    assert_eq!(
        acacia_node_destroy_deferred(FfiEntity(1), f32::NAN),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_node_destroy_deferred(FfiEntity(1), -0.01),
        StatusCode::InvalidArgument
    );
}

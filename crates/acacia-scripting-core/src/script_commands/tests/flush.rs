use super::*;

#[test]
fn deferred_mode_default_off() {
    exit_deferred();
    assert!(!is_deferred());
}

#[test]
fn enter_exit_deferred() {
    exit_deferred();
    enter_deferred();
    assert!(is_deferred());
    exit_deferred();
    assert!(!is_deferred());
}

#[test]
fn nested_deferred_scopes_exit_independently() {
    exit_deferred();
    enter_deferred();
    enter_deferred();
    exit_deferred();
    assert!(is_deferred());
    exit_deferred();
    assert!(!is_deferred());
}

#[test]
fn world_bound_scopes_reject_a_different_world() {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    let mut first = setup();
    let mut second = setup();
    // SAFETY: `first` remains live until the scope drops.
    let scope = unsafe { DeferredCommandScope::enter_raw(&mut first) };

    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        DeferredCommandScope::enter_raw(&mut second)
    }));

    assert!(result.is_err());
    scope.commit();
    assert!(!is_deferred());
}

#[test]
fn rollback_releases_reserved_clone_roots_without_despawn_observers() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let mut world = setup();
    let source = world.spawn();
    let root = world.reserve_entity();
    let observer_calls = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&observer_calls);
    world.register_despawn_observer(move |_, entity| {
        if entity == root {
            observed.fetch_add(1, Ordering::SeqCst);
        }
    });

    {
        // SAFETY: `world` remains live and exclusive until `scope` drops.
        let _scope = unsafe { DeferredCommandScope::enter_raw(&mut world) };
        push_command(CoreCommand::CloneRecursiveInto { source, root });
    }

    assert!(!world.is_alive(root));
    assert_eq!(observer_calls.load(Ordering::SeqCst), 0);
    assert!(take_commands().is_empty());
}

#[test]
fn apply_unwind_releases_unprocessed_reserved_clone_roots() {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    let mut world = setup();
    let doomed = world.spawn();
    let source = world.spawn();
    let root = world.reserve_entity();
    world.register_despawn_observer(move |_, entity| {
        if entity == doomed {
            panic!("injected command application panic");
        }
    });

    let result = catch_unwind(AssertUnwindSafe(|| {
        apply_core_commands(
            &mut world,
            vec![
                CoreCommand::Despawn(doomed),
                CoreCommand::CloneRecursiveInto { source, root },
            ],
        )
    }));

    assert!(result.is_err());
    assert!(!world.is_alive(root));
    assert!(!is_deferred());
}

#[test]
fn push_and_take_commands() {
    let _ = take_commands();
    let entity = Entity::new(0, 1);
    push_command(CoreCommand::Despawn(entity));
    push_command(CoreCommand::SetActive {
        entity,
        active: false,
    });
    let cmds = take_commands();
    assert_eq!(cmds.len(), 2);
    assert!(take_commands().is_empty());
}

#[test]
fn taking_commands_preserves_queue_capacity() {
    let _ = take_commands();
    CORE_COMMANDS.with(|buffer| buffer.borrow_mut().commands.reserve(8));
    let capacity = CORE_COMMANDS.with(|buffer| buffer.borrow().commands.capacity());

    push_command(CoreCommand::Despawn(Entity::new(0, 1)));
    let commands = take_commands();

    assert_eq!(commands.len(), 1);
    CORE_COMMANDS.with(|buffer| {
        let buffer = buffer.borrow();
        assert!(buffer.commands.is_empty());
        assert_eq!(buffer.commands.capacity(), capacity);
    });
}

#[test]
fn taking_world_commands_preserves_queue_capacity() {
    let _ = take_world_commands();
    WORLD_COMMANDS.with(|c| c.borrow_mut().reserve(8));
    let capacity = WORLD_COMMANDS.with(|c| c.borrow().capacity());

    push_world_command(|_| {});
    let commands = take_world_commands();

    assert_eq!(commands.len(), 1);
    WORLD_COMMANDS.with(|c| {
        let commands = c.borrow();
        assert!(commands.is_empty());
        assert_eq!(commands.capacity(), capacity);
    });
}

#[test]
fn nested_command_status_scope_does_not_poison_outer_scope() {
    struct UnclonableComponent;

    let mut world = setup();
    world.register_component::<UnclonableComponent>("UnclonableComponent");
    let source = world.spawn();
    world.add_component(source, UnclonableComponent);

    let outer = CommandStatusScope::enter();
    let inner_status = CommandStatusScope::capture(|| preflight_recursive_clone(&world, source));

    assert_eq!(inner_status, StatusCode::InvalidArgument);
    assert_eq!(outer.finish(StatusCode::Ok), StatusCode::Ok);
}

#[test]
fn flush_despawn_defers_until_flush() {
    let mut world = setup();
    let entity = world.spawn();
    assert!(world.is_alive(entity));

    push_command(CoreCommand::Despawn(entity));
    assert!(
        world.is_alive(entity),
        "entity must still be alive before flush"
    );

    flush_core_commands(&mut world);
    assert!(!world.is_alive(entity), "entity must be dead after flush");
}

#[test]
fn flush_recursive_despawn_defers_subtree_until_flush() {
    let mut world = setup();
    let root = world.spawn();
    let child = world.spawn();
    let grandchild = world.spawn();
    let sibling = world.spawn();
    world.set_parent(child, root);
    world.set_parent(grandchild, child);

    push_command(CoreCommand::DespawnRecursive(root));
    assert!(world.is_alive(root));
    assert!(world.is_alive(child));
    assert!(world.is_alive(grandchild));

    flush_core_commands(&mut world);

    assert!(!world.is_alive(root));
    assert!(!world.is_alive(child));
    assert!(!world.is_alive(grandchild));
    assert!(world.is_alive(sibling));
}

#[test]
fn flush_set_parent() {
    let mut world = setup();
    let parent = world.spawn();
    let child = world.spawn();

    push_command(CoreCommand::SetParent { child, parent });
    flush_core_commands(&mut world);

    let p = world.get_component::<acacia_ecs::hierarchy::Parent>(child);
    assert!(p.is_some());
    assert_eq!(p.unwrap().0, parent);
}

#[test]
fn flush_remove_parent() {
    let mut world = setup();
    let parent = world.spawn();
    let child = world.spawn();
    world.set_parent(child, parent);

    push_command(CoreCommand::RemoveParent(child));
    flush_core_commands(&mut world);

    let p = world.get_component::<acacia_ecs::hierarchy::Parent>(child);
    assert!(p.is_none());
}

#[test]
fn flush_set_active() {
    let mut world = setup();
    let entity = world.spawn();

    push_command(CoreCommand::SetActive {
        entity,
        active: false,
    });
    flush_core_commands(&mut world);

    let disabled = world
        .get_component::<acacia_ecs::disable::Disabled>(entity)
        .is_some();
    assert!(disabled, "entity must be disabled after flush");
}

#[test]
fn flush_skips_dead_entities() {
    let mut world = setup();
    let entity = world.spawn();
    world.despawn(entity);

    push_command(CoreCommand::SetActive {
        entity,
        active: false,
    });
    flush_core_commands(&mut world);
}

#[test]
fn flush_preserves_command_order() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    use acacia_core::ComponentTypeId;
    use acacia_ecs::world::ComponentHook;

    let mut world = setup();
    let parent = world.spawn();
    let child = world.spawn();
    let parent_was_added = Arc::new(AtomicBool::new(false));
    let observed = parent_was_added.clone();
    world.on_add(
        ComponentTypeId::of::<acacia_ecs::hierarchy::Parent>(),
        ComponentHook {
            label: "observe_ordered_parent_add",
            callback: Arc::new(move |_, entity| {
                if entity == child {
                    observed.store(true, Ordering::SeqCst);
                }
            }),
        },
    );

    push_command(CoreCommand::SetParent { child, parent });
    push_command(CoreCommand::Despawn(parent));

    flush_core_commands(&mut world);

    assert!(!world.is_alive(parent));
    assert!(parent_was_added.load(Ordering::SeqCst));
    assert!(
        world
            .get_component::<acacia_ecs::hierarchy::Parent>(child)
            .is_none(),
        "despawning the parent must not leave a dangling hierarchy edge"
    );
}

#[test]
fn observer_spillover_runs_after_the_existing_fifo_suffix() {
    let mut world = setup();
    let doomed = world.spawn();
    let target = world.spawn();
    world.register_despawn_observer(move |_, entity| {
        if entity == doomed {
            push_command(CoreCommand::SetActive {
                entity: target,
                active: true,
            });
        }
    });
    push_command(CoreCommand::Despawn(doomed));
    push_command(CoreCommand::SetActive {
        entity: target,
        active: false,
    });

    flush_core_commands(&mut world);

    assert!(world.is_active_in_hierarchy(target));
}

#[test]
fn flush_insert_component_by_id() {
    let mut world = setup();
    let entity = world.spawn();

    let comp_id = ComponentTypeId::next_dynamic();
    // SAFETY: `[u8; 4]` is Send + Sync and the registration uses its exact
    // layout with no custom glue.
    unsafe {
        world.component_registry_mut().register_by_id(
            comp_id,
            std::alloc::Layout::new::<[u8; 4]>(),
            None,
            None,
            "TestComp",
        );
    }

    let data = vec![1u8, 2, 3, 4];
    // SAFETY: `data` is one complete `[u8; 4]` registered above, ownership is
    // transferred into the token, and no other value owns these bytes.
    let value = unsafe { DeferredComponentValue::new(comp_id, data) };
    push_command(CoreCommand::InsertComponentById { entity, value });

    assert!(
        !world.has_component_by_id(entity, comp_id),
        "component must not exist before flush"
    );

    flush_core_commands(&mut world);

    assert!(
        world.has_component_by_id(entity, comp_id),
        "component must exist after flush"
    );
}

#[test]
fn flush_remove_component_by_id() {
    let mut world = setup();
    let entity = world.spawn();

    let comp_id = ComponentTypeId::next_dynamic();
    // SAFETY: `[u8; 4]` is Send + Sync and the registration uses its exact
    // layout with no custom glue.
    unsafe {
        world.component_registry_mut().register_by_id(
            comp_id,
            std::alloc::Layout::new::<[u8; 4]>(),
            None,
            None,
            "TestComp",
        );
    }
    let data = [0u8; 4];
    unsafe {
        let _ = world.add_component_by_id(entity, comp_id, data.as_ptr(), 4);
    }

    push_command(CoreCommand::RemoveComponentById {
        entity,
        component_id: comp_id,
    });

    flush_core_commands(&mut world);

    assert!(
        !world.has_component_by_id(entity, comp_id),
        "component must be removed after flush"
    );
}

#[test]
fn flush_clone_recursive_into_reserved_root() {
    unsafe fn clone_test_comp(src: *const u8, dst: *mut u8) {
        // SAFETY: The registrar contract below establishes both pointers as
        // valid for one `[u8; 4]`, and those regions cannot overlap.
        unsafe {
            std::ptr::copy_nonoverlapping(src, dst, std::mem::size_of::<[u8; 4]>());
        }
    }

    let mut world = setup();

    let comp_id = ComponentTypeId::next_dynamic();
    // SAFETY: `[u8; 4]` is Send + Sync and the registration uses its exact
    // layout. `clone_test_comp` writes one independent copy, and no drop glue
    // is required.
    unsafe {
        world.component_registry_mut().register_by_id(
            comp_id,
            std::alloc::Layout::new::<[u8; 4]>(),
            None,
            Some(clone_test_comp),
            "TestComp",
        );
    }

    // A prototype carrying the component.
    let proto = world.spawn();
    let data = [7u8, 0, 0, 0];
    unsafe {
        let _ = world.add_component_by_id(proto, comp_id, data.as_ptr(), 4);
    }

    // The destination root is reserved up front: alive immediately, but empty.
    let root = world.reserve_entity();
    assert!(world.is_alive(root), "reserved root is alive before flush");
    assert!(
        !world.has_component_by_id(root, comp_id),
        "reserved root has no component before flush"
    );

    push_command(CoreCommand::CloneRecursiveInto {
        source: proto,
        root,
    });
    assert!(
        !world.has_component_by_id(root, comp_id),
        "the clone is deferred until flush"
    );

    flush_core_commands(&mut world);

    assert!(
        world.has_component_by_id(root, comp_id),
        "the prototype is cloned onto the reserved root at flush"
    );
}

#[test]
fn flush_clone_recursive_into_rejects_nested_unclonable_component() {
    struct UnclonableComponent;

    let mut world = setup();
    world.register_component::<UnclonableComponent>("UnclonableComponent");
    let proto = world.spawn();
    let child = world.spawn();
    world.add_component(child, UnclonableComponent);
    world.set_parent(child, proto);
    let root = world.reserve_entity();
    let before_entities = world.all_entities().collect::<Vec<_>>();

    push_command(CoreCommand::CloneRecursiveInto {
        source: proto,
        root,
    });
    let status = flush_core_commands(&mut world);

    assert_eq!(status, StatusCode::InvalidArgument);
    assert!(
        !world.is_alive(root),
        "the rejected reservation is recycled"
    );
    assert_eq!(
        world.all_entities().collect::<Vec<_>>(),
        before_entities
            .into_iter()
            .filter(|entity| *entity != root)
            .collect::<Vec<_>>()
    );
    let error = crate::error_buffer::peek_last_error();
    assert!(error.contains("UnclonableComponent"));
    assert!(error.contains("World::register_clonable_component"));
}

#[test]
fn flush_clone_recursive_into_recycles_root_when_source_died_earlier() {
    let mut world = setup();
    let source = world.spawn();
    let root = world.reserve_entity();

    push_command(CoreCommand::Despawn(source));
    push_command(CoreCommand::CloneRecursiveInto { source, root });
    let status = flush_core_commands(&mut world);

    assert_eq!(status, StatusCode::EntityDead);
    assert!(!world.is_alive(source));
    assert!(!world.is_alive(root));
    assert!(crate::error_buffer::peek_last_error().contains("cannot clone dead source entity"));
}

#[test]
fn flush_set_name() {
    let mut world = setup();
    world.register_component::<acacia_ecs::tags::Name>("Name");
    let entity = world.spawn();

    push_command(CoreCommand::SetName {
        entity,
        name: "Player".to_string(),
    });
    flush_core_commands(&mut world);

    let name = world.get_component::<acacia_ecs::tags::Name>(entity);
    assert!(name.is_some(), "Name must exist after flush");
    assert_eq!(name.unwrap().0, "Player");
}

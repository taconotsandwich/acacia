use acacia_core::engine::EntityBits;
use std::sync::{Arc, Mutex};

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
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let first = setup();
    let second = setup();
    let scope = DeferredCommandScope::enter_without_write_access(&first);

    let result = catch_unwind(AssertUnwindSafe(|| {
        DeferredCommandScope::enter_without_write_access(&second)
    }));

    assert!(result.is_err());
    scope.commit();
    assert!(!is_deferred());
}

#[test]
fn rollback_releases_reserved_clone_roots_without_despawn_observers() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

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
        let _scope = DeferredWorldScope::enter(&mut world);
        push_command(CoreCommand::CloneRecursiveInto { source, root });
    }

    assert!(!world.is_alive(root));
    assert_eq!(observer_calls.load(Ordering::SeqCst), 0);
    assert!(take_commands().is_empty());
}

#[test]
fn apply_unwind_releases_unprocessed_reserved_clone_roots() {
    use std::panic::{AssertUnwindSafe, catch_unwind};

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
    push_command(CoreCommand::SetActive { entity, active: false });
    let cmds = take_commands();
    assert_eq!(cmds.len(), 2);
    assert!(take_commands().is_empty());
}

#[test]
fn taking_commands_preserves_queue_capacity() {
    let _ = take_commands();
    with_core_commands(|buffer| buffer.borrow_mut().commands.reserve(8));
    let capacity = with_core_commands(|buffer| buffer.borrow().commands.capacity());

    push_command(CoreCommand::Despawn(Entity::new(0, 1)));
    let commands = take_commands();

    assert_eq!(commands.len(), 1);
    with_core_commands(|buffer| {
        let buffer = buffer.borrow();
        assert!(buffer.commands.is_empty());
        assert_eq!(buffer.commands.capacity(), capacity);
    });
}

#[test]
fn domain_mutations_follow_structural_order_and_rollback_with_the_scope() {
    let _ = take_commands();
    let mut world = World::new();
    let entity = world.spawn();
    let observations = Arc::new(Mutex::new(Vec::new()));
    let mut outer = DeferredWorldScope::enter(&mut world);
    let before = observations.clone();
    push_world_command(move |world| before.lock().unwrap().push(world.is_alive(entity)));
    {
        let _inner = DeferredWorldScope::enter(outer.world());
        let discarded = observations.clone();
        push_world_command(move |_| discarded.lock().unwrap().push(false));
    }
    push_command(CoreCommand::DespawnRecursive(entity));
    let after = observations.clone();
    push_world_command(move |world| after.lock().unwrap().push(world.is_alive(entity)));
    outer.commit();
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert_eq!(*observations.lock().unwrap(), [true, false]);
}

#[test]
fn nested_command_status_scope_does_not_poison_outer_scope() {
    #[derive(acacia_ecs::Component)]
    #[component(clone = never)]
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

/// The text of every error logged while it is the subscriber.
#[derive(Clone, Default)]
struct LoggedErrors(Arc<Mutex<Vec<String>>>);

impl tracing::Subscriber for LoggedErrors {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        *metadata.level() == tracing::Level::ERROR
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        event.record(&mut |_: &tracing::field::Field, value: &dyn core::fmt::Debug| {
            self.0.lock().unwrap().push(format!("{value:?}"));
        });
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

fn queue_failure(reason: &'static str) {
    push_reserved_world_command(Vec::new(), move |_| {
        crate::error_buffer::set_last_error(reason);
        StatusCode::InvalidArgument
    });
}

#[test]
fn a_queued_failure_is_logged_unless_a_status_scope_takes_it() {
    let mut world = setup();
    let logged = LoggedErrors::default();
    acacia_tracing_test_support::with_subscriber(logged.clone(), || {
        queue_failure("the first reason");
        push_world_command(|_| {});
        queue_failure("the second reason");
        assert_eq!(flush_core_commands(&mut world), StatusCode::InvalidArgument);
        assert_eq!(
            logged.0.lock().unwrap().split_off(0),
            [
                "a queued script command failed (InvalidArgument): the first reason",
                "a queued script command failed (InvalidArgument): the second reason",
            ],
        );

        let scope = CommandStatusScope::enter();
        queue_failure("the scope's reason");
        flush_core_commands(&mut world);
        crate::error_buffer::set_last_error("a later message");
        assert_eq!(scope.finish(StatusCode::Ok), StatusCode::InvalidArgument);
        assert_eq!(crate::error_buffer::peek_last_error(), "the scope's reason");
        assert_eq!(*logged.0.lock().unwrap(), Vec::<String>::new());
    });
}

#[test]
fn flush_despawn_defers_until_flush() {
    let mut world = setup();
    let entity = world.spawn();
    assert!(world.is_alive(entity));

    push_command(CoreCommand::Despawn(entity));
    assert!(world.is_alive(entity), "entity must still be alive before flush");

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

    push_command(CoreCommand::SetActive { entity, active: false });
    flush_core_commands(&mut world);

    let disabled = world.get_component::<acacia_ecs::disable::Disabled>(entity).is_some();
    assert!(disabled, "entity must be disabled after flush");
}

#[test]
fn flush_skips_dead_entities() {
    let mut world = setup();
    let entity = world.spawn();
    world.despawn(entity);

    push_command(CoreCommand::SetActive { entity, active: false });
    flush_core_commands(&mut world);
}

#[test]
fn flush_preserves_command_order() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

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
        world.get_component::<acacia_ecs::hierarchy::Parent>(child).is_none(),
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
    world.component_registry_mut().register_by_id(
        comp_id,
        std::alloc::Layout::new::<[u8; 4]>(),
        None,
        None,
        "TestComp",
    );

    let data = vec![1u8, 2, 3, 4];
    let value = DeferredComponentValue::new(comp_id, data);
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
    world.component_registry_mut().register_by_id(
        comp_id,
        std::alloc::Layout::new::<[u8; 4]>(),
        None,
        None,
        "TestComp",
    );
    let data = [0u8; 4];
    let _ = world.add_component_by_id(entity, comp_id, &data);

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
    let mut world = setup();

    let comp_id = ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        comp_id,
        std::alloc::Layout::new::<[u8; 4]>(),
        None,
        Some(acacia_core::CloneFn::new(
            std::alloc::Layout::new::<[u8; 4]>(),
            |source, destination| destination.copy_from_slice(source),
        )),
        "TestComp",
    );

    // A prototype carrying the component.
    let proto = world.spawn();
    let data = [7u8, 0, 0, 0];
    let _ = world.add_component_by_id(proto, comp_id, &data);

    // The destination root is reserved up front: alive immediately, but empty.
    let root = world.reserve_entity();
    assert!(world.is_alive(root), "reserved root is alive before flush");
    assert!(
        !world.has_component_by_id(root, comp_id),
        "reserved root has no component before flush"
    );

    push_command(CoreCommand::CloneRecursiveInto { source: proto, root });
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
    #[derive(acacia_ecs::Component)]
    #[component(clone = never)]
    struct UnclonableComponent;

    let mut world = setup();
    world.register_component::<UnclonableComponent>("UnclonableComponent");
    let proto = world.spawn();
    let child = world.spawn();
    world.add_component(child, UnclonableComponent);
    world.set_parent(child, proto);
    let root = world.reserve_entity();
    let before_entities = world.entities().collect::<Vec<_>>();

    push_command(CoreCommand::CloneRecursiveInto { source: proto, root });
    let status = flush_core_commands(&mut world);

    assert_eq!(status, StatusCode::InvalidArgument);
    assert!(!world.is_alive(root), "the rejected reservation is recycled");
    assert_eq!(
        world.entities().collect::<Vec<_>>(),
        before_entities
            .into_iter()
            .filter(|entity| *entity != root)
            .collect::<Vec<_>>()
    );
    let error = crate::error_buffer::peek_last_error();
    assert!(error.contains("UnclonableComponent"));
    assert!(error.contains("refuses to be copied"), "{error}");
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

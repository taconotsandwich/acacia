use super::fixtures::{add_script, register_script_type, setup_world_with_dispatcher};
use super::*;

thread_local! {
    static UPDATE_DESTROY_TARGET: Cell<Option<FfiEntity>> = const { Cell::new(None) };
    static UPDATE_DESTROY_STATUS: Cell<Option<StatusCode>> = const { Cell::new(None) };
    static UPDATE_DESTROY_TARGET_ALIVE: Cell<bool> = const { Cell::new(false) };
    static UPDATE_TOGGLE_TARGET: Cell<Option<(FfiEntity, FfiScriptTypeId)>> = const { Cell::new(None) };
    static UPDATE_TOGGLE_STATUSES: RefCell<Vec<StatusCode>> = const { RefCell::new(Vec::new()) };
}

fn hook_update_destroys_node(_gc: u64, _entity: u64, _dt: f32) {
    let Some(target) = UPDATE_DESTROY_TARGET.with(Cell::take) else {
        return;
    };
    let status = crate::ffi::node::acacia_node_destroy(target);
    let target = Entity::from(target);
    let alive = world_ptr::with_world(|world| world.is_alive(target)).unwrap_or(false);
    UPDATE_DESTROY_STATUS.with(|value| value.set(Some(status)));
    UPDATE_DESTROY_TARGET_ALIVE.with(|value| value.set(alive));
}

fn hook_update_toggles_script(_gc: u64, _entity: u64, _dt: f32) {
    let Some((target, script_type)) = UPDATE_TOGGLE_TARGET.with(Cell::take) else {
        return;
    };
    let attachment_identity = world_ptr::with_world(|world| {
        world
            .resource::<ManagedScriptStore>()
            .get(Entity::from(target), ScriptTypeId::from(script_type))
            .map(ManagedScriptEntry::attachment_identity)
    })
    .flatten()
    .expect("toggle target attachment identity");
    let disabled = crate::ffi::script::acacia_script_set_enabled(
        target,
        script_type,
        attachment_identity,
        FfiBool::FALSE,
    );
    let enabled = crate::ffi::script::acacia_script_set_enabled(
        target,
        script_type,
        attachment_identity,
        FfiBool::TRUE,
    );
    UPDATE_TOGGLE_STATUSES.with(|statuses| {
        statuses.borrow_mut().extend([disabled, enabled]);
    });
}

#[test]
fn update_node_destroy_flushes_after_reverse_dispatch_and_then_fires_teardown() {
    reset_counts();
    UPDATE_DESTROY_TARGET.with(|value| value.set(None));
    UPDATE_DESTROY_STATUS.with(|value| value.set(None));
    UPDATE_DESTROY_TARGET_ALIVE.with(|value| value.set(false));

    let mut world = setup_world_with_dispatcher();
    acacia_node::register_node_runtime_components(&mut world);
    install_script_teardown_observer(&mut world);
    let script_type = ScriptTypeId(581);
    register_script_type(
        &mut world,
        script_type,
        "DestroyingNode",
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    let root = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(child, root);
    add_script(
        &mut world,
        root,
        script_type,
        5810,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );
    UPDATE_DESTROY_TARGET.with(|value| value.set(Some(FfiEntity::from(root))));
    HOOK_UPDATE.with(|hook| hook.set(Some(hook_update_destroys_node)));

    script_update(&mut world, 0.016);

    assert_eq!(UPDATE_DESTROY_STATUS.with(Cell::get), Some(StatusCode::Ok));
    assert!(UPDATE_DESTROY_TARGET_ALIVE.with(Cell::get));
    assert!(!world.is_alive(root));
    assert!(!world.is_alive(child));
    assert_eq!(destroy_count(), 1);
    assert_eq!(batch_calls(), vec![(PHASE_UPDATE, 1)]);
}

#[test]
fn update_enabled_transitions_queue_fifo_without_nested_reverse_dispatch() {
    reset_counts();
    UPDATE_TOGGLE_TARGET.with(|value| value.set(None));
    UPDATE_TOGGLE_STATUSES.with(|statuses| statuses.borrow_mut().clear());

    let mut world = setup_world_with_dispatcher();
    let controller_type = ScriptTypeId(582);
    let target_type = ScriptTypeId(583);
    register_script_type(
        &mut world,
        controller_type,
        "ToggleController",
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    register_script_type(
        &mut world,
        target_type,
        "ToggleTarget",
        CallbackMask(CallbackMask::CB_ON_ENABLE | CallbackMask::CB_ON_DISABLE),
    );
    let controller = world.spawn();
    let target = world.spawn();
    add_script(
        &mut world,
        controller,
        controller_type,
        5820,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );
    add_script(
        &mut world,
        target,
        target_type,
        5830,
        CallbackMask(CallbackMask::CB_ON_ENABLE | CallbackMask::CB_ON_DISABLE),
        true,
        true,
    );
    UPDATE_TOGGLE_TARGET.with(|value| {
        value.set(Some((
            FfiEntity::from(target),
            FfiScriptTypeId(target_type.0),
        )));
    });
    HOOK_UPDATE.with(|hook| hook.set(Some(hook_update_toggles_script)));

    script_update(&mut world, 0.016);

    assert_eq!(
        UPDATE_TOGGLE_STATUSES.with(|statuses| statuses.borrow().clone()),
        vec![StatusCode::Ok, StatusCode::Ok]
    );
    assert_eq!(
        CONTROL_ORDER.with(|order| order.borrow().clone()),
        vec![
            ScriptDispatchControl::Disable,
            ScriptDispatchControl::Enable
        ]
    );
    assert_eq!(disable_count(), 1);
    assert_eq!(enable_count(), 1);
    assert!(acacia_scripting_core::managed_component::is_enabled(
        &world,
        target,
        target_type
    ));
}

#[test]
fn rejected_nested_world_scope_preserves_outer_commands() {
    register_test_domain_effects();
    #[derive(Default)]
    struct WorldCommandCount(u32);
    impl acacia_ecs::Resource for WorldCommandCount {}

    discard_script_commands(&mut World::new());
    let mut outer_world = World::new();
    let target = outer_world.spawn();
    outer_world.insert_resource(WorldCommandCount::default());
    let base_camera = outer_world.spawn();
    let overlay_camera = outer_world.spawn();
    let mut nested_world = World::new();
    let nested_callback_ran = Cell::new(false);

    let outer_ran = run_script_dispatch_scope(&mut outer_world, |_world| {
        script_commands::push_command(script_commands::CoreCommand::Despawn(target));
        script_commands::push_world_command(|world| {
            world.resource_mut::<WorldCommandCount>().0 += 1;
        });
        crate::domain_commands::push_domain_command(RecordDomainEffect {
            entity: base_camera,
            overlay: overlay_camera,
        });
        let nested_ran = run_script_dispatch_scope(&mut nested_world, |_world| {
            nested_callback_ran.set(true);
        });
        assert!(!nested_ran);
        {
            let queued = crate::domain_commands::take_domain_commands();
            assert_eq!(queued.len(), 1);
            for command in queued {
                crate::domain_commands::push_domain_command(command);
            }
        }
    });

    assert!(outer_ran);
    assert!(!nested_callback_ran.get());
    assert!(!outer_world.is_alive(target));
    assert_eq!(outer_world.resource::<WorldCommandCount>().0, 1);
    {
        assert_eq!(
            outer_world
                .resource::<RecordedDomainEffects>()
                .effects(base_camera),
            [overlay_camera]
        );
        assert!(crate::domain_commands::take_domain_commands().is_empty());
    }
    discard_script_commands(&mut outer_world);
}

#[test]
fn nested_dispatch_effects_follow_the_outer_transaction() {
    register_test_domain_effects();
    use acacia_scripting_core::script_commands::DeferredWorldScope;

    discard_script_commands(&mut World::new());
    for commit in [false, true] {
        let mut world = World::new();
        let target = world.spawn();
        let base = world.spawn();
        let overlay = world.spawn();
        let mut outer = DeferredWorldScope::enter(&mut world);
        assert!(run_script_dispatch_scope(outer.world(), |world| {
            script_commands::push_command(script_commands::CoreCommand::Despawn(target));
            crate::domain_commands::push_domain_command(RecordDomainEffect {
                entity: base,
                overlay,
            });
            assert!(world.is_alive(target));
        }));
        assert!(outer.world().is_alive(target));
        assert!(crate::domain_commands::take_domain_commands().is_empty());
        if commit {
            outer.commit();
        } else {
            drop(outer);
        }
        script_commands::flush_core_commands(&mut world);
        crate::domain_commands::flush_domain_commands(&mut world);
        assert_eq!(world.is_alive(target), !commit);
        {
            let overlays = world
                .get_resource::<RecordedDomainEffects>()
                .map(|stack| stack.effects(base).to_vec());
            if commit {
                assert_eq!(overlays, Some(vec![overlay]));
            } else {
                assert!(overlays.is_none_or(|entries| entries.is_empty()));
            }
        }
    }
}

#[cfg(feature = "dimension-3d")]
thread_local! {
    static SEALED_TELEPORT: Cell<Option<(Entity, Entity)>> = const { Cell::new(None) };
    static SEALED_TELEPORT_STATUS: Cell<Option<StatusCode>> = const { Cell::new(None) };
}

#[cfg(feature = "dimension-3d")]
fn hook_update_queues_history_before_teleport(_gc: u64, _entity: u64, _dt: f32) {
    let (entity, overlay) = SEALED_TELEPORT.with(Cell::get).unwrap();
    script_commands::push_world_command(World::begin_transform_motion_frame);
    let destination: acacia_scripting_core::types::FfiTransform3D = acacia_ecs::LocalTransform3D {
        position: glam::Vec3::new(10.0, 0.0, 0.0),
        ..Default::default()
    }
    .into();
    let status = acacia_scripting_core::ffi::transform3d::acacia_entity_teleport_transform_3d(
        entity.into(),
        Some(&destination),
    );
    SEALED_TELEPORT_STATUS.with(|value| value.set(Some(status)));
    assert_eq!(
        status,
        StatusCode::Ok,
        "the snapshot is still open during dispatch"
    );
    assert_eq!(
        script_commands::overlay_get(entity)
            .unwrap()
            .position
            .unwrap()
            .x,
        10.0
    );
    crate::domain_commands::push_domain_command(RecordDomainEffect { entity, overlay });
}

#[cfg(feature = "dimension-3d")]
#[test]
fn accepted_teleport_crossing_the_seal_fails_update_before_domain_effects() {
    register_test_domain_effects();
    discard_script_commands(&mut World::new());
    reset_counts();
    let mut world = setup_world_with_dispatcher();
    acacia_node::register_node_runtime_components(&mut world);
    let entity = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.propagate_transforms_3d();
    let overlay = world.spawn();
    let tid = ScriptTypeId(586);
    register_script_type(
        &mut world,
        tid,
        "TeleportAcrossHistorySeal",
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    add_script(
        &mut world,
        entity,
        tid,
        5860,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );
    SEALED_TELEPORT.with(|value| value.set(Some((entity, overlay))));
    SEALED_TELEPORT_STATUS.with(|value| value.set(None));
    HOOK_UPDATE.with(|value| value.set(Some(hook_update_queues_history_before_teleport)));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        script_update(&mut world, 0.016);
    }));
    assert_eq!(SEALED_TELEPORT_STATUS.with(Cell::get), Some(StatusCode::Ok));
    assert!(
        result.is_err(),
        "an accepted but refused teleport must not disappear at flush"
    );
    assert!(acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(&world));
    assert_eq!(
        world
            .get_component::<acacia_ecs::LocalTransform3D>(entity)
            .unwrap()
            .position
            .x,
        0.0
    );
    assert_eq!(
        world
            .get_component::<acacia_ecs::GlobalTransform3D>(entity)
            .unwrap()
            .position
            .x,
        0.0
    );
    assert!(
        world
            .resource::<acacia_ecs::TransformMotionResets>()
            .get(entity)
            .is_none()
    );
    assert!(script_commands::take_commands().is_empty());
    assert!(crate::domain_commands::take_domain_commands().is_empty());
    assert!(script_commands::overlay_get(entity).is_none());
    assert!(!script_commands::is_deferred());
    assert!(world_ptr::with_world(|_| ()).is_none());
    assert!(
        world
            .get_resource::<RecordedDomainEffects>()
            .is_none_or(|stack| stack.effects(entity).is_empty())
    );
    discard_script_commands(&mut world);
    acacia_scripting_core::script_fatal::clear();
}

#[test]
fn dispatch_window_panic_releases_a_pending_recursive_clone_root() {
    use script_commands::{CoreCommand, push_command, take_leaked_reserved_roots};

    discard_script_commands(&mut World::new());
    let _ = take_leaked_reserved_roots();
    let mut world = World::new();
    let source = world.spawn();
    let mut root = None;
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut window = crate::systems::guards::ScriptDispatchWindow::open(&mut world)
            .expect("no script world is bound");
        window.dispatch(|world| {
            let reserved = world.reserve_entity();
            root = Some(reserved);
            push_command(CoreCommand::CloneRecursiveInto {
                source,
                root: reserved,
            });
        });
        panic!("dispatch pass failed before its commit");
    }));

    assert_eq!(
        failure.unwrap_err().downcast_ref::<&str>(),
        Some(&"dispatch pass failed before its commit")
    );
    let root = root.expect("the dispatch ran");
    assert!(!world.is_reserved_entity(root));
    assert_eq!(world.alive_count(), 1);
    assert!(script_commands::take_commands().is_empty());
    assert!(take_leaked_reserved_roots().is_empty());
    assert!(!script_commands::is_deferred());
}

#[derive(Default)]
struct RecordedDomainEffects(std::collections::HashMap<Entity, Vec<Entity>>);

impl acacia_ecs::Resource for RecordedDomainEffects {}

impl RecordedDomainEffects {
    fn effects(&self, entity: Entity) -> &[Entity] {
        self.0.get(&entity).map_or(&[], Vec::as_slice)
    }
}

struct RecordDomainEffect {
    entity: Entity,
    overlay: Entity,
}

fn register_test_domain_effects() {
    crate::domain_commands::register_domain_command::<RecordDomainEffect>(|world, command| {
        if world.get_resource::<RecordedDomainEffects>().is_none() {
            world.insert_resource(RecordedDomainEffects::default());
        }
        world
            .resource_mut::<RecordedDomainEffects>()
            .0
            .entry(command.entity)
            .or_default()
            .push(command.overlay);
    });
}

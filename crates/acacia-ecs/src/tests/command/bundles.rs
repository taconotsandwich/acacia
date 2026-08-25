use super::*;

#[test]
fn world_bundle_uses_one_archetype_transition() {
    let mut world = World::new();
    let entity = world.spawn_bundle((
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        Velocity {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        },
        Health { hp: 70 },
        BundleMarker,
    ));

    assert_eq!(world.structural_epoch(), 1);
    assert_eq!(world.archetypes().len(), 2);
    assert_eq!(
        world
            .archetypes()
            .find_add_target(ArchetypeId::EMPTY, ComponentTypeId::of::<Position>()),
        None
    );
    assert_eq!(
        world.get::<Health>(entity).as_deref(),
        Some(&Health { hp: 70 })
    );
    assert!(world.get::<BundleMarker>(entity).is_some());
}

#[test]
fn deferred_bundle_skips_empty_archetype_transition() {
    let mut world = World::new();
    let mut queue = CommandQueue::new();
    let entity = {
        let cell = WorldAccess::from_world(&mut world);
        let mut commands = Commands::new(&mut queue, cell);
        commands.spawn((Health { hp: 90 }, BundleMarker))
    };

    assert_eq!(world.structural_epoch(), 0);
    assert_eq!(queue.commands.len(), 1);
    assert!(queue.apply(&mut world));
    assert_eq!(world.structural_epoch(), 1);
    assert_eq!(world.archetypes().len(), 2);
    assert_eq!(
        world.get::<Health>(entity).as_deref(),
        Some(&Health { hp: 90 })
    );
}

#[test]
fn bundle_overwrites_and_adds_with_one_transition() {
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(
        entity,
        Position {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    );
    let epoch = world.structural_epoch();

    world.insert_bundle(
        entity,
        (
            Position {
                x: 9.0,
                y: 8.0,
                z: 7.0,
            },
            Velocity {
                x: 2.0,
                y: 3.0,
                z: 4.0,
            },
            Health { hp: 55 },
        ),
    );

    assert_eq!(world.structural_epoch(), epoch + 1);
    assert_eq!(world.archetypes().len(), 3);
    assert_eq!(world.get::<Position>(entity).unwrap().x, 9.0);
    assert_eq!(
        world.get::<Health>(entity).as_deref(),
        Some(&Health { hp: 55 })
    );
}

#[test]
fn bundle_replacement_preserves_added_and_marks_changed() {
    let mut world = World::new();
    let entity = world.spawn_bundle((Position {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    },));
    let reader = ChangeReader::from_cursor(world.change_cursor());

    world.insert_bundle(
        entity,
        (
            Position {
                x: 9.0,
                y: 8.0,
                z: 7.0,
            },
            Velocity {
                x: 4.0,
                y: 5.0,
                z: 6.0,
            },
        ),
    );

    let read = world.change_read(&reader);
    let position = world
        .component_change_by_id(entity, ComponentTypeId::of::<Position>(), read)
        .expect("position remains present");
    assert!(!position.added);
    assert!(position.changed);
    let velocity = world
        .component_change_by_id(entity, ComponentTypeId::of::<Velocity>(), read)
        .expect("velocity was added");
    assert!(velocity.added);
    assert!(!velocity.changed);
}

#[test]
fn reserved_bundle_components_are_reported_added() {
    let mut world = World::new();
    let reader = ChangeReader::from_start();
    let entity = world.spawn_bundle((
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        Velocity {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        },
    ));
    let read = world.change_read(&reader);

    for component_id in [
        ComponentTypeId::of::<Position>(),
        ComponentTypeId::of::<Velocity>(),
    ] {
        let change = world
            .component_change_by_id(entity, component_id, read)
            .expect("bundle component exists");
        assert!(change.added);
        assert!(!change.changed);
    }
}

#[test]
fn bundle_replacement_drops_old_value_once() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let entity = world.spawn_bundle((DropTracked {
        drops: Arc::clone(&drops),
        value: 1,
    },));

    world.insert_bundle(
        entity,
        (
            DropTracked {
                drops: Arc::clone(&drops),
                value: 2,
            },
            BundleMarker,
        ),
    );

    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(world.get::<DropTracked>(entity).unwrap().value, 2);
    drop(world);
    assert_eq!(drops.load(Ordering::SeqCst), 2);
}

#[test]
fn bundle_replacement_remains_owned_when_old_drop_unwinds() {
    let old_a_drops = Arc::new(AtomicUsize::new(0));
    let old_b_drops = Arc::new(AtomicUsize::new(0));
    let new_a_drops = Arc::new(AtomicUsize::new(0));
    let new_b_drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let entity = world.spawn_bundle((
        UnwindDropA(UnwindDropValue {
            drops: Arc::clone(&old_a_drops),
            value: 1,
            panic_on_drop: false,
        }),
        UnwindDropB(UnwindDropValue {
            drops: Arc::clone(&old_b_drops),
            value: 1,
            panic_on_drop: true,
        }),
    ));
    let epoch = world.structural_epoch();

    let result = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
        world.insert_bundle(
            entity,
            (
                UnwindDropA(UnwindDropValue {
                    drops: Arc::clone(&new_a_drops),
                    value: 2,
                    panic_on_drop: false,
                }),
                UnwindDropB(UnwindDropValue {
                    drops: Arc::clone(&new_b_drops),
                    value: 2,
                    panic_on_drop: false,
                }),
                BundleMarker,
            ),
        );
    }));

    assert!(result.is_err());
    assert_eq!(world.structural_epoch(), epoch + 1);
    assert_eq!(world.get::<UnwindDropA>(entity).unwrap().0.value, 2);
    assert_eq!(world.get::<UnwindDropB>(entity).unwrap().0.value, 2);
    assert!(world.get::<BundleMarker>(entity).is_some());
    assert_eq!(old_a_drops.load(Ordering::SeqCst), 1);
    assert_eq!(old_b_drops.load(Ordering::SeqCst), 1);
    assert_eq!(new_a_drops.load(Ordering::SeqCst), 0);
    assert_eq!(new_b_drops.load(Ordering::SeqCst), 0);

    assert!(world.remove_component::<UnwindDropA>(entity));
    assert!(world.remove_component::<UnwindDropB>(entity));
    assert_eq!(new_a_drops.load(Ordering::SeqCst), 1);
    assert_eq!(new_b_drops.load(Ordering::SeqCst), 1);
}

#[test]
fn bundle_in_place_replacement_keeps_structural_epoch() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let entity = world.spawn_bundle((
        DropTracked {
            drops: Arc::clone(&drops),
            value: 1,
        },
        Health { hp: 1 },
    ));
    let epoch = world.structural_epoch();
    let reader = ChangeReader::from_cursor(world.change_cursor());

    world.insert_bundle(
        entity,
        (
            DropTracked {
                drops: Arc::clone(&drops),
                value: 2,
            },
            Health { hp: 2 },
        ),
    );

    assert_eq!(world.structural_epoch(), epoch);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(world.get::<DropTracked>(entity).unwrap().value, 2);
    assert_eq!(
        world.get::<Health>(entity).as_deref(),
        Some(&Health { hp: 2 })
    );
    let read = world.change_read(&reader);
    for component_id in [
        ComponentTypeId::of::<DropTracked>(),
        ComponentTypeId::of::<Health>(),
    ] {
        let change = world
            .component_change_by_id(entity, component_id, read)
            .expect("component remains present");
        assert!(!change.added);
        assert!(change.changed);
    }
    drop(world);
    assert_eq!(drops.load(Ordering::SeqCst), 2);
}

#[test]
#[should_panic(expected = "bundle contains the same component type more than once")]
fn bundle_rejects_duplicate_component_types() {
    let mut world = World::new();
    world.spawn_bundle((Health { hp: 1 }, Health { hp: 2 }));
}

#[test]
fn explicit_bundle_value_overrides_requirement_default() {
    let mut world = World::new();
    world.register_component::<RequiredValue>(RequiredValue::name());
    let requires_id = world.register_component::<RequiresValue>(RequiresValue::name());
    assert!(
        world
            .component_registry_mut()
            .add_required::<RequiredValue>(
                requires_id,
                RequiredValue::name(),
                RemovalPolicy::Prevent,
            )
    );
    world.component_registry_mut().rebuild_required_by();

    let hook_order = Arc::new(Mutex::new(Vec::new()));
    for (type_id, label) in [
        (requires_id, "requires"),
        (ComponentTypeId::of::<RequiredValue>(), "required"),
    ] {
        let hook_order = Arc::clone(&hook_order);
        world.on_add(
            type_id,
            ComponentHook {
                label,
                callback: Arc::new(move |_, _| {
                    hook_order.lock().unwrap().push(label);
                }),
            },
        );
    }

    let entity = world.spawn_bundle((RequiresValue, RequiredValue(42)));

    assert_eq!(world.get::<RequiredValue>(entity).unwrap().0, 42);
    assert_eq!(
        hook_order.lock().unwrap().as_slice(),
        &["requires", "required"]
    );
    assert_eq!(world.structural_epoch(), 1);
}

use super::*;

#[test]
fn command_batches_share_one_queue_entry() {
    let mut world = World::new();
    let mut queue = CommandQueue::new();
    let entities = {
        // SAFETY: this batch scope alone uses `world` and its allocator until `commands` drops.
        let mut commands = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        commands.spawn_batch((0..8).map(|hp| (Health { hp }, BundleMarker)))
    };

    assert_eq!(queue.commands.len(), 1);
    assert!(queue.apply(&mut world));
    assert_eq!(world.archetypes().len(), 2);
    for (expected, entity) in entities.into_iter().enumerate() {
        assert_eq!(world.get::<Health>(entity).unwrap().hp, expected as u32);
    }
}

#[test]
fn insert_remove_and_despawn_batches_apply_in_order() {
    let mut world = World::new();
    let entities = world.spawn_batch((0..4).map(|_| (BundleMarker,)));
    let mut queue = CommandQueue::new();

    {
        // SAFETY: this batch scope alone uses `world` and its allocator until `commands` drops.
        let mut commands = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        commands.insert_batch(
            entities
                .iter()
                .copied()
                .enumerate()
                .map(|(hp, entity)| (entity, (Health { hp: hp as u32 },))),
        );
    }
    assert_eq!(queue.commands.len(), 1);
    assert!(queue.apply(&mut world));

    {
        // SAFETY: this removal scope alone uses `world` and its allocator until `commands` drops.
        let mut commands = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        commands.remove_batch::<Health, _>(entities.iter().copied());
        commands.despawn_batch(entities.iter().copied());
    }
    assert_eq!(queue.commands.len(), 2);
    assert!(queue.apply(&mut world));
    assert!(entities.iter().all(|entity| !world.is_alive(*entity)));
}

#[test]
fn commands_execute_in_order() {
    let mut world = World::new();
    let e = world.spawn();
    let mut queue = CommandQueue::new();
    {
        // SAFETY: this command scope alone uses `world` and its allocator until `cmds` drops.
        let mut cmds = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        cmds.insert(e, Health { hp: 100 });
        cmds.insert(
            e,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
    }
    queue.apply(&mut world);
    assert_eq!(world.get::<Health>(e), Some(&Health { hp: 100 }));
    assert_eq!(
        world.get::<Position>(e),
        Some(&Position {
            x: 1.0,
            y: 0.0,
            z: 0.0
        })
    );
}

#[test]
fn spawn_then_insert_via_commands() {
    let mut world = World::new();
    let mut queue = CommandQueue::new();
    let entity = {
        // SAFETY: this spawn scope alone uses `world` and its allocator until `cmds` drops.
        let mut cmds = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        let e = cmds.spawn_empty();
        cmds.insert(e, Health { hp: 75 });
        e
    };
    queue.apply(&mut world);
    assert!(world.is_alive(entity));
    assert_eq!(world.get::<Health>(entity), Some(&Health { hp: 75 }));
}

#[test]
fn empty_queue_apply_returns_false() {
    let mut world = World::new();
    let mut queue = CommandQueue::new();
    assert!(!queue.apply(&mut world));
}

#[test]
fn apply_reuses_command_storage() {
    let mut world = World::new();
    let e = world.spawn();
    let mut queue = CommandQueue::new();
    queue.commands.reserve(4);
    let command_capacity = queue.commands.capacity();

    queue.push(InsertCommand {
        entity: e,
        value: Health { hp: 1 },
    });
    queue.push(InsertCommand {
        entity: e,
        value: Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    });
    assert!(queue.apply(&mut world));
    assert!(queue.commands.is_empty());
    assert!(queue.applying.is_empty());
    assert_eq!(queue.commands.capacity(), command_capacity);
    let applying_capacity = queue.applying.capacity();

    queue.push(InsertCommand {
        entity: e,
        value: Health { hp: 2 },
    });
    queue.push(InsertCommand {
        entity: e,
        value: Velocity {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
    });
    assert!(queue.apply(&mut world));
    assert!(queue.commands.is_empty());
    assert!(queue.applying.is_empty());
    assert_eq!(queue.commands.capacity(), command_capacity);
    assert_eq!(queue.applying.capacity(), applying_capacity);
    assert_eq!(world.get::<Health>(e), Some(&Health { hp: 2 }));
    assert_eq!(
        world.get::<Position>(e),
        Some(&Position {
            x: 1.0,
            y: 0.0,
            z: 0.0
        })
    );
    assert_eq!(
        world.get::<Velocity>(e),
        Some(&Velocity {
            x: 0.0,
            y: 1.0,
            z: 0.0
        })
    );
}

#[test]
fn bundle_single_component() {
    let mut world = World::new();
    let mut queue = CommandQueue::new();
    let entity = {
        // SAFETY: this bundle scope alone uses `world` and its allocator until `cmds` drops.
        let mut cmds = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        cmds.spawn((Velocity {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },))
    };
    queue.apply(&mut world);
    assert!(world.is_alive(entity));
    assert_eq!(
        world.get::<Velocity>(entity),
        Some(&Velocity {
            x: 1.0,
            y: 2.0,
            z: 3.0
        })
    );
}

#[test]
fn spawn_then_despawn_same_entity() {
    let mut world = World::new();
    let mut queue = CommandQueue::new();
    let entity = {
        // SAFETY: this spawn scope alone uses `world` and its allocator until `cmds` drops.
        let mut cmds = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        let e = cmds.spawn_empty();
        cmds.despawn(e);
        e
    };
    queue.apply(&mut world);
    assert!(!world.is_alive(entity));
}

#[test]
fn despawn_delayed_registers_pending() {
    let mut world = World::new();
    let e = world.spawn();
    let mut queue = CommandQueue::new();
    {
        // SAFETY: this timer scope alone uses `world` and its allocator until `cmds` drops.
        let mut cmds = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        cmds.despawn_delayed(e, 1.0);
    }
    queue.apply(&mut world);
    // Entity still alive -- timer hasn't elapsed.
    assert!(world.is_alive(e));
    // Ticking less than the delay leaves it alive.
    world.tick_delayed_destroys(0.5);
    assert!(world.is_alive(e));
    // Ticking the rest of the delay despawns it.
    world.tick_delayed_destroys(0.5);
    assert!(!world.is_alive(e));
}

#[test]
fn despawn_delayed_zero_despawns_on_first_tick() {
    let mut world = World::new();
    let e = world.spawn();
    let mut queue = CommandQueue::new();
    {
        // SAFETY: this zero-delay scope alone uses `world` and its allocator until `cmds` drops.
        let mut cmds = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        cmds.despawn_delayed(e, 0.0);
    }
    queue.apply(&mut world);
    assert!(world.is_alive(e));
    world.tick_delayed_destroys(0.0);
    assert!(!world.is_alive(e));
}

#[test]
fn despawn_delayed_dead_entity_is_noop() {
    let mut world = World::new();
    let e = world.spawn();
    world.despawn(e);
    let mut queue = CommandQueue::new();
    {
        // SAFETY: this dead-entity scope alone uses `world` and its allocator until `cmds` drops.
        let mut cmds = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        cmds.despawn_delayed(e, 0.1);
    }
    // Command for a dead entity should not push to delayed_destroys.
    queue.apply(&mut world);
    // No panic -- just a no-op.
    world.tick_delayed_destroys(1.0);
}

#[test]
fn panic_guard_preserves_remaining_commands() {
    use std::panic;

    struct PanicCommand;
    impl Command for PanicCommand {
        fn apply(self: Box<Self>, _world: &mut World) {
            panic!("intentional panic");
        }
    }

    let mut world = World::new();
    let mut queue = CommandQueue::new();
    let e = world.spawn();
    queue.push(InsertCommand {
        entity: e,
        value: Health { hp: 1 },
    });
    queue.push(PanicCommand);
    queue.push(InsertCommand {
        entity: e,
        value: Position {
            x: 9.0,
            y: 0.0,
            z: 0.0,
        },
    });

    let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        queue.apply(&mut world);
    }));
    assert!(result.is_err());

    assert_eq!(world.get::<Health>(e), Some(&Health { hp: 1 }));
    assert!(world.get::<Position>(e).is_none());

    queue.apply(&mut world);
    assert_eq!(
        world.get::<Position>(e),
        Some(&Position {
            x: 9.0,
            y: 0.0,
            z: 0.0
        })
    );
}

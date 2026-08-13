use super::*;

#[test]
fn spawn_via_commands_and_flush() {
    let mut world = World::new();
    let mut queue = CommandQueue::new();
    let entity = {
        // SAFETY: this spawn scope alone uses `world` and its allocator until `cmds` drops.
        let mut cmds = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        cmds.spawn_empty()
    };
    assert!(world.is_alive(entity));
    queue.apply(&mut world);
    assert!(world.is_alive(entity));
}

#[test]
fn despawn_via_commands() {
    let mut world = World::new();
    let e = world.spawn();
    assert!(world.is_alive(e));

    let mut queue = CommandQueue::new();
    {
        // SAFETY: this despawn scope alone uses `world` and its allocator until `cmds` drops.
        let mut cmds = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        cmds.despawn(e);
    }
    assert!(world.is_alive(e));
    queue.apply(&mut world);
    assert!(!world.is_alive(e));
}

#[test]
fn insert_component_via_commands() {
    let mut world = World::new();
    let e = world.spawn();
    let mut queue = CommandQueue::new();
    {
        // SAFETY: this insert scope alone uses `world` and its allocator until `cmds` drops.
        let mut cmds = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        cmds.insert(e, Health { hp: 42 });
    }
    assert!(world.get::<Health>(e).is_none());
    queue.apply(&mut world);
    assert_eq!(world.get::<Health>(e), Some(&Health { hp: 42 }));
}

#[test]
fn remove_component_via_commands() {
    let mut world = World::new();
    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    let mut queue = CommandQueue::new();
    {
        // SAFETY: this remove scope alone uses `world` and its allocator until `cmds` drops.
        let mut cmds = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        cmds.remove::<Health>(e);
    }
    assert!(world.get::<Health>(e).is_some());
    queue.apply(&mut world);
    assert!(world.get::<Health>(e).is_none());
}

#[test]
fn bundle_spawn() {
    let mut world = World::new();
    let mut queue = CommandQueue::new();
    let entity = {
        // SAFETY: this bundle scope alone uses `world` and its allocator until `cmds` drops.
        let mut cmds = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        cmds.spawn((
            Position {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            Health { hp: 50 },
        ))
    };
    queue.apply(&mut world);
    assert!(world.is_alive(entity));
    assert_eq!(
        world.get::<Position>(entity),
        Some(&Position {
            x: 1.0,
            y: 2.0,
            z: 3.0
        })
    );
    assert_eq!(world.get::<Health>(entity), Some(&Health { hp: 50 }));
}

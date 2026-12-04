use super::*;

#[test]
fn spawn_via_commands_and_flush() {
    let mut world = World::new();
    let mut queue = CommandQueue::new();
    let entity = {
        let cell = WorldAccess::from_world(&mut world);
        let mut cmds = Commands::new(&mut queue, cell);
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
        let cell = WorldAccess::from_world(&mut world);
        let mut cmds = Commands::new(&mut queue, cell);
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
        let cell = WorldAccess::from_world(&mut world);
        let mut cmds = Commands::new(&mut queue, cell);
        cmds.insert(e, Health { hp: 42 });
    }
    assert!(world.get::<Health>(e).is_none());
    queue.apply(&mut world);
    assert_eq!(world.get::<Health>(e).as_deref(), Some(&Health { hp: 42 }));
}

#[test]
fn remove_component_via_commands() {
    let mut world = World::new();
    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    let mut queue = CommandQueue::new();
    {
        let cell = WorldAccess::from_world(&mut world);
        let mut cmds = Commands::new(&mut queue, cell);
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
        let cell = WorldAccess::from_world(&mut world);
        let mut cmds = Commands::new(&mut queue, cell);
        cmds.spawn((Position { x: 1.0, y: 2.0, z: 3.0 }, Health { hp: 50 }))
    };
    queue.apply(&mut world);
    assert!(world.is_alive(entity));
    assert_eq!(
        world.get::<Position>(entity).as_deref(),
        Some(&Position { x: 1.0, y: 2.0, z: 3.0 })
    );
    assert_eq!(world.get::<Health>(entity).as_deref(), Some(&Health { hp: 50 }));
}

#[test]
fn remove_parent_is_deferred_and_preserves_siblings() {
    use crate::hierarchy::{Children, Parent};

    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<crate::Disabled>("Disabled");
    let parent = world.spawn();
    let child = world.spawn();
    let sibling = world.spawn();
    world.set_parent(child, parent);
    world.set_parent(sibling, parent);
    world.set_active(parent, false);

    let mut queue = CommandQueue::new();
    Commands::new(&mut queue, WorldAccess::from_world(&mut world)).remove_parent(child);
    assert_eq!(world.get::<Parent>(child).unwrap().0, parent);
    assert!(!world.is_active_in_hierarchy(child));

    assert!(queue.apply(&mut world));
    assert!(world.get::<Parent>(child).is_none());
    assert!(world.is_active_in_hierarchy(child));
    assert_eq!(world.get::<Parent>(sibling).unwrap().0, parent);
    assert!(!world.is_active_in_hierarchy(sibling));
    assert_eq!(world.get::<Children>(parent).unwrap().0.as_slice(), &[sibling]);
}

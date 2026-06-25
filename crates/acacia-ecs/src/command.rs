use std::marker::PhantomData;

use acacia_core::Entity;

use crate::component::Component;
use crate::world::World;
use crate::world_cell::UnsafeWorldCell;

/// A deferred operation to apply to the World.
pub trait Command: Send + Sync + 'static {
    fn apply(self: Box<Self>, world: &mut World);
}

/// A queue of deferred commands to be flushed at phase boundaries.
pub struct CommandQueue {
    commands: Vec<Box<dyn Command>>,
    applying: Vec<Box<dyn Command>>,
}

impl CommandQueue {
    pub fn new() -> Self {
        Self {
            commands: Vec::new(),
            applying: Vec::new(),
        }
    }

    /// Apply all queued commands to the world. Returns true if any commands were applied.
    ///
    /// Uses a drop guard to ensure that if a command panics, remaining commands
    /// are preserved in the queue rather than being lost.
    pub fn apply(&mut self, world: &mut World) -> bool {
        if self.commands.is_empty() {
            return false;
        }
        self.applying.extend(self.commands.drain(..));
        self.applying.reverse();

        struct PanicGuard<'a> {
            commands: &'a mut Vec<Box<dyn Command>>,
            applying: &'a mut Vec<Box<dyn Command>>,
        }

        impl Drop for PanicGuard<'_> {
            fn drop(&mut self) {
                if !self.applying.is_empty() {
                    self.applying.reverse();
                    self.commands.append(self.applying);
                }
            }
        }

        let guard = PanicGuard {
            commands: &mut self.commands,
            applying: &mut self.applying,
        };

        while let Some(cmd) = guard.applying.pop() {
            cmd.apply(world);
        }
        true
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    fn push<C: Command>(&mut self, command: C) {
        self.commands.push(Box::new(command));
    }
}

impl Default for CommandQueue {
    fn default() -> Self {
        Self::new()
    }
}

/// Handle for building deferred world mutations inside a system.
pub struct Commands<'a> {
    queue: &'a mut CommandQueue,
    world: UnsafeWorldCell<'a>,
}

impl<'a> Commands<'a> {
    pub fn new(queue: &'a mut CommandQueue, world: UnsafeWorldCell<'a>) -> Self {
        Self { queue, world }
    }

    /// Add an arbitrary command to the queue.
    pub fn add<C: Command>(&mut self, command: C) {
        self.queue.push(command);
    }

    /// Reserve an entity handle immediately (allocates index+generation from
    /// freelist), but defer archetype insertion to flush.
    pub fn spawn_empty(&mut self) -> Entity {
        // SAFETY: reserve_entity_raw accesses only the entity allocator fields
        // through raw pointer field projection, never creating `&mut World`.
        // No other system param touches the entity allocator concurrently.
        let entity = unsafe { self.world.reserve_entity() };
        self.queue.push(SpawnCommand { entity });
        entity
    }

    /// Reserve entity + defer component insertion via Bundle.
    pub fn spawn<B: Bundle + Send + Sync>(&mut self, bundle: B) -> Entity {
        let entity = self.spawn_empty();
        self.queue.push(InsertBundleCommand { entity, bundle });
        entity
    }

    /// Defer despawn.
    pub fn despawn(&mut self, entity: Entity) {
        self.queue.push(DespawnCommand { entity });
    }

    /// Defer despawn after `delay_secs` of game time.
    pub fn despawn_delayed(&mut self, entity: Entity, delay_secs: f32) {
        self.queue
            .push(DespawnDelayedCommand { entity, delay_secs });
    }

    /// Defer single component insertion.
    pub fn insert<T: Component + Send + Sync>(&mut self, entity: Entity, value: T) {
        self.queue.push(InsertCommand { entity, value });
    }

    /// Defer single component removal.
    pub fn remove<T: Component + Send + Sync>(&mut self, entity: Entity) {
        self.queue.push(RemoveCommand::<T> {
            entity,
            _marker: PhantomData,
        });
    }

    /// Defer reparenting: sets `parent` as the new parent of `child`.
    /// Silently skips if either entity is dead at flush time.
    pub fn set_parent(&mut self, child: Entity, parent: Entity) {
        self.queue.push(SetParentCommand { child, parent });
    }

    /// Defer removal of `child`'s parent.
    /// Silently skips if `child` is dead at flush time.
    pub fn remove_parent(&mut self, child: Entity) {
        self.queue.push(RemoveParentCommand { child });
    }

    /// Defer recursive despawn of `entity` and all of its descendants.
    /// Silently skips if `entity` is dead at flush time.
    pub fn despawn_recursive(&mut self, entity: Entity) {
        self.queue.push(DespawnRecursiveCommand { entity });
    }

    /// Defer enabling or disabling `entity` (and its subtree).
    /// Silently skips if `entity` is dead at flush time.
    pub fn set_active(&mut self, entity: Entity, active: bool) {
        self.queue.push(SetActiveCommand { entity, active });
    }
}

// ---------------------------------------------------------------------------
// Built-in commands
// ---------------------------------------------------------------------------

struct SpawnCommand {
    entity: Entity,
}

impl Command for SpawnCommand {
    fn apply(self: Box<Self>, world: &mut World) {
        world.flush_reserved_entity(self.entity);
    }
}

struct DespawnCommand {
    entity: Entity,
}

impl Command for DespawnCommand {
    fn apply(self: Box<Self>, world: &mut World) {
        world.despawn(self.entity);
    }
}

struct DespawnDelayedCommand {
    entity: Entity,
    delay_secs: f32,
}

impl Command for DespawnDelayedCommand {
    fn apply(self: Box<Self>, world: &mut World) {
        if world.is_alive(self.entity) {
            world.push_delayed_destroy(self.entity, self.delay_secs);
        }
    }
}

struct InsertCommand<T: Component + Send + Sync> {
    entity: Entity,
    value: T,
}

impl<T: Component + Send + Sync> Command for InsertCommand<T> {
    fn apply(self: Box<Self>, world: &mut World) {
        if world.is_alive(self.entity) {
            world.insert(self.entity, self.value);
        }
    }
}

struct RemoveCommand<T: Component + Send + Sync> {
    entity: Entity,
    _marker: PhantomData<T>,
}

impl<T: Component + Send + Sync> Command for RemoveCommand<T> {
    fn apply(self: Box<Self>, world: &mut World) {
        if world.is_alive(self.entity) {
            world.remove::<T>(self.entity);
        }
    }
}

struct InsertBundleCommand<B: Bundle + Send + Sync> {
    entity: Entity,
    bundle: B,
}

impl<B: Bundle + Send + Sync> Command for InsertBundleCommand<B> {
    fn apply(self: Box<Self>, world: &mut World) {
        if world.is_alive(self.entity) {
            self.bundle.apply(self.entity, world);
        }
    }
}

struct SetParentCommand {
    child: Entity,
    parent: Entity,
}

impl Command for SetParentCommand {
    fn apply(self: Box<Self>, world: &mut World) {
        if world.is_alive(self.child) && world.is_alive(self.parent) {
            world.set_parent(self.child, self.parent);
        }
    }
}

struct RemoveParentCommand {
    child: Entity,
}

impl Command for RemoveParentCommand {
    fn apply(self: Box<Self>, world: &mut World) {
        if world.is_alive(self.child) {
            world.remove_parent(self.child);
        }
    }
}

struct DespawnRecursiveCommand {
    entity: Entity,
}

impl Command for DespawnRecursiveCommand {
    fn apply(self: Box<Self>, world: &mut World) {
        if world.is_alive(self.entity) {
            world.despawn_recursive(self.entity);
        }
    }
}

struct SetActiveCommand {
    entity: Entity,
    active: bool,
}

impl Command for SetActiveCommand {
    fn apply(self: Box<Self>, world: &mut World) {
        if world.is_alive(self.entity) {
            world.set_active(self.entity, self.active);
        }
    }
}

// ---------------------------------------------------------------------------
// Bundle trait
// ---------------------------------------------------------------------------

/// A collection of components that can be inserted together.
pub trait Bundle: Send + Sync + 'static {
    fn apply(self, entity: Entity, world: &mut World);
}

impl<T: Component + Send + Sync> Bundle for (T,) {
    fn apply(self, entity: Entity, world: &mut World) {
        world.insert(entity, self.0);
    }
}

macro_rules! impl_bundle_tuple {
    ($($idx:tt : $name:ident),+) => {
        impl<$($name: Component + Send + Sync),+> Bundle for ($($name,)+) {
            fn apply(self, entity: Entity, world: &mut World) {
                $(world.insert(entity, self.$idx);)+
            }
        }
    };
}

impl_bundle_tuple!(0: A, 1: B);
impl_bundle_tuple!(0: A, 1: B, 2: C);
impl_bundle_tuple!(0: A, 1: B, 2: C, 3: D);
impl_bundle_tuple!(0: A, 1: B, 2: C, 3: D, 4: E);
impl_bundle_tuple!(0: A, 1: B, 2: C, 3: D, 4: E, 5: F1);
impl_bundle_tuple!(0: A, 1: B, 2: C, 3: D, 4: E, 5: F1, 6: G);
impl_bundle_tuple!(0: A, 1: B, 2: C, 3: D, 4: E, 5: F1, 6: G, 7: H);
impl_bundle_tuple!(0: A, 1: B, 2: C, 3: D, 4: E, 5: F1, 6: G, 7: H, 8: I1);
impl_bundle_tuple!(0: A, 1: B, 2: C, 3: D, 4: E, 5: F1, 6: G, 7: H, 8: I1, 9: J);
impl_bundle_tuple!(0: A, 1: B, 2: C, 3: D, 4: E, 5: F1, 6: G, 7: H, 8: I1, 9: J, 10: K);
impl_bundle_tuple!(0: A, 1: B, 2: C, 3: D, 4: E, 5: F1, 6: G, 7: H, 8: I1, 9: J, 10: K, 11: L);

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::component::{Health, Position, Velocity};

    #[test]
    fn spawn_via_commands_and_flush() {
        let mut world = World::new();
        let mut queue = CommandQueue::new();
        let entity = {
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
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
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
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
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut cmds = Commands::new(&mut queue, cell);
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
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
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
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut cmds = Commands::new(&mut queue, cell);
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

    #[test]
    fn commands_execute_in_order() {
        let mut world = World::new();
        let e = world.spawn();
        let mut queue = CommandQueue::new();
        {
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut cmds = Commands::new(&mut queue, cell);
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
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut cmds = Commands::new(&mut queue, cell);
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
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut cmds = Commands::new(&mut queue, cell);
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
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut cmds = Commands::new(&mut queue, cell);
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
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut cmds = Commands::new(&mut queue, cell);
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
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut cmds = Commands::new(&mut queue, cell);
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
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut cmds = Commands::new(&mut queue, cell);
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
}

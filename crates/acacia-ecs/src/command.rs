use std::marker::PhantomData;

use acacia_core::Entity;

use crate::component::Component;
use crate::world::{BundleComponent, World};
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
        // The bundle insertion can place a reserved entity directly into its
        // final archetype, so it does not need a preceding SpawnCommand.
        let entity = unsafe { self.world.reserve_entity() };
        self.queue.push(InsertBundleCommand { entity, bundle });
        entity
    }

    /// Reserve multiple entities and defer their bundles in one command-box
    /// allocation. Each entity is inserted directly into its final archetype.
    pub fn spawn_batch<B, I>(&mut self, bundles: I) -> Vec<Entity>
    where
        B: Bundle + Send + Sync,
        I: IntoIterator<Item = B>,
    {
        let bundles: Vec<B> = bundles.into_iter().collect();
        let mut entries = Vec::with_capacity(bundles.len());
        let mut entities = Vec::with_capacity(bundles.len());
        for bundle in bundles {
            let entity = unsafe { self.world.reserve_entity() };
            entries.push((entity, bundle));
            entities.push(entity);
        }
        if !entries.is_empty() {
            self.queue.push(InsertBundleBatchCommand { entries });
        }
        entities
    }

    /// Defer despawn.
    pub fn despawn(&mut self, entity: Entity) {
        self.queue.push(DespawnCommand { entity });
    }

    pub fn despawn_batch<I>(&mut self, entities: I)
    where
        I: IntoIterator<Item = Entity>,
    {
        let entities: Vec<Entity> = entities.into_iter().collect();
        if !entities.is_empty() {
            self.queue.push(DespawnBatchCommand { entities });
        }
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

    /// Defer one bulk bundle insertion.
    pub fn insert_bundle<B: Bundle + Send + Sync>(&mut self, entity: Entity, bundle: B) {
        self.queue.push(InsertBundleCommand { entity, bundle });
    }

    /// Defer homogeneous bundle insertions in one command-box allocation.
    pub fn insert_batch<B, I>(&mut self, entries: I)
    where
        B: Bundle + Send + Sync,
        I: IntoIterator<Item = (Entity, B)>,
    {
        let entries: Vec<(Entity, B)> = entries.into_iter().collect();
        if !entries.is_empty() {
            self.queue.push(InsertBundleBatchCommand { entries });
        }
    }

    /// Defer single component removal.
    pub fn remove<T: Component + Send + Sync>(&mut self, entity: Entity) {
        self.queue.push(RemoveCommand::<T> {
            entity,
            _marker: PhantomData,
        });
    }

    /// Defer homogeneous component removals in one command-box allocation.
    pub fn remove_batch<T, I>(&mut self, entities: I)
    where
        T: Component + Send + Sync,
        I: IntoIterator<Item = Entity>,
    {
        let entities: Vec<Entity> = entities.into_iter().collect();
        if !entities.is_empty() {
            self.queue.push(RemoveBatchCommand::<T> {
                entities,
                _marker: PhantomData,
            });
        }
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

struct DespawnBatchCommand {
    entities: Vec<Entity>,
}

impl Command for DespawnBatchCommand {
    fn apply(self: Box<Self>, world: &mut World) {
        for entity in self.entities {
            world.despawn(entity);
        }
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

struct RemoveBatchCommand<T: Component + Send + Sync> {
    entities: Vec<Entity>,
    _marker: PhantomData<T>,
}

impl<T: Component + Send + Sync> Command for RemoveBatchCommand<T> {
    fn apply(self: Box<Self>, world: &mut World) {
        for entity in self.entities {
            if world.is_alive(entity) {
                world.remove::<T>(entity);
            }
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

struct InsertBundleBatchCommand<B: Bundle + Send + Sync> {
    entries: Vec<(Entity, B)>,
}

impl<B: Bundle + Send + Sync> Command for InsertBundleBatchCommand<B> {
    fn apply(self: Box<Self>, world: &mut World) {
        for (entity, bundle) in self.entries {
            if world.is_alive(entity) {
                bundle.apply(entity, world);
            }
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

macro_rules! impl_bundle_tuple {
    ($($idx:tt : $name:ident),+) => {
        impl<$($name: Component + Send + Sync),+> Bundle for ($($name,)+) {
            fn apply(self, entity: Entity, world: &mut World) {
                $(world.register_component::<$name>($name::name());)+
                let bundle = std::mem::ManuallyDrop::new(self);
                let components = [$(BundleComponent::new(&bundle.$idx)),+];
                let hook_types = unsafe {
                    world.insert_bundle_components(entity, &components)
                };
                world.finish_bundle_insert(entity, &hook_types);
            }
        }
    };
}

impl_bundle_tuple!(0: A);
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

impl World {
    pub fn spawn_bundle<B: Bundle>(&mut self, bundle: B) -> Entity {
        let entity = self.reserve_entity();
        bundle.apply(entity, self);
        entity
    }

    pub fn insert_bundle<B: Bundle>(&mut self, entity: Entity, bundle: B) {
        bundle.apply(entity, self);
    }

    pub fn spawn_batch<B, I>(&mut self, bundles: I) -> Vec<Entity>
    where
        B: Bundle,
        I: IntoIterator<Item = B>,
    {
        bundles
            .into_iter()
            .map(|bundle| self.spawn_bundle(bundle))
            .collect()
    }

    pub fn insert_batch<B, I>(&mut self, entries: I)
    where
        B: Bundle,
        I: IntoIterator<Item = (Entity, B)>,
    {
        for (entity, bundle) in entries {
            if self.is_alive(entity) {
                bundle.apply(entity, self);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::component::{Health, Position, Velocity};
    use crate::world::ComponentHook;
    use crate::ChangeReader;
    use acacia_core::{ArchetypeId, ComponentTypeId, RemovalPolicy};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    #[derive(acacia_derive::Component)]
    struct BundleMarker;

    #[derive(acacia_derive::Component)]
    struct RequiredValue(u32);

    impl Default for RequiredValue {
        fn default() -> Self {
            Self(7)
        }
    }

    #[derive(acacia_derive::Component)]
    struct RequiresValue;

    #[derive(acacia_derive::Component)]
    struct DropTracked {
        drops: Arc<AtomicUsize>,
        value: u32,
    }

    impl Drop for DropTracked {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct UnwindDropValue {
        drops: Arc<AtomicUsize>,
        value: u32,
        panic_on_drop: bool,
    }

    impl Drop for UnwindDropValue {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::SeqCst);
            if self.panic_on_drop {
                panic!("forced component drop panic");
            }
        }
    }

    #[derive(acacia_derive::Component)]
    struct UnwindDropA(UnwindDropValue);

    #[derive(acacia_derive::Component)]
    struct UnwindDropB(UnwindDropValue);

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
        assert_eq!(world.get::<Health>(entity), Some(&Health { hp: 70 }));
        assert!(world.get::<BundleMarker>(entity).is_some());
    }

    #[test]
    fn deferred_bundle_skips_empty_archetype_transition() {
        let mut world = World::new();
        let mut queue = CommandQueue::new();
        let entity = {
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut commands = Commands::new(&mut queue, cell);
            commands.spawn((Health { hp: 90 }, BundleMarker))
        };

        assert_eq!(world.structural_epoch(), 0);
        assert_eq!(queue.commands.len(), 1);
        assert!(queue.apply(&mut world));
        assert_eq!(world.structural_epoch(), 1);
        assert_eq!(world.archetypes().len(), 2);
        assert_eq!(world.get::<Health>(entity), Some(&Health { hp: 90 }));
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
        assert_eq!(world.get::<Health>(entity), Some(&Health { hp: 55 }));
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

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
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
        assert_eq!(world.get::<Health>(entity), Some(&Health { hp: 2 }));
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
        world
            .component_registry_mut()
            .get_mut(requires_id)
            .unwrap()
            .add_required::<RequiredValue>(RequiredValue::name(), RemovalPolicy::Prevent);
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

    #[test]
    fn command_batches_share_one_queue_entry() {
        let mut world = World::new();
        let mut queue = CommandQueue::new();
        let entities = {
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut commands = Commands::new(&mut queue, cell);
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
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut commands = Commands::new(&mut queue, cell);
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
            let cell = unsafe { UnsafeWorldCell::new(&mut world) };
            let mut commands = Commands::new(&mut queue, cell);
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

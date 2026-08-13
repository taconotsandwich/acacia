use std::marker::PhantomData;

use acacia_core::Entity;

use crate::component::Component;
use crate::world::{BundleComponent, World};
use crate::world_access::WorldAccess;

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
        self.applying.append(&mut self.commands);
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
    world: WorldAccess<'a>,
}

impl<'a> Commands<'a> {
    /// Create a deferred command handle.
    ///
    /// # Safety
    ///
    /// The caller must guarantee that no other handle or reference mutates the
    /// same `World`'s entity allocator for the lifetime of this handle.
    ///
    /// The compiling example keeps the `compile_fail` assertion honest: API
    /// drift must break the pair instead of making the negative case pass.
    ///
    /// ```compile_fail
    /// use acacia_ecs::command::{CommandQueue, Commands};
    /// use acacia_ecs::world::World;
    /// use acacia_ecs::world_access::WorldAccess;
    ///
    /// let mut world = World::new();
    /// let mut queue = CommandQueue::new();
    /// // SAFETY: no other reference to `world` exists, and the capability remains local.
    /// let access = unsafe { WorldAccess::from_world(&mut world) };
    /// Commands::new(&mut queue, access);
    /// ```
    ///
    /// ```
    /// use acacia_ecs::command::{CommandQueue, Commands};
    /// use acacia_ecs::world::World;
    /// use acacia_ecs::world_access::WorldAccess;
    ///
    /// let mut world = World::new();
    /// let mut queue = CommandQueue::new();
    /// // SAFETY: this scope alone uses `world` and its entity allocator.
    /// unsafe {
    ///     let access = WorldAccess::from_world(&mut world);
    ///     Commands::new(&mut queue, access);
    /// }
    /// ```
    pub unsafe fn new(queue: &'a mut CommandQueue, world: WorldAccess<'a>) -> Self {
        Self { queue, world }
    }

    /// Add an arbitrary command to the queue.
    pub fn add<C: Command>(&mut self, command: C) {
        self.queue.push(command);
    }

    /// Reserve an entity handle immediately (allocates index+generation from
    /// freelist), but defer archetype insertion to flush.
    pub fn spawn_empty(&mut self) -> Entity {
        // SAFETY: `Commands::new`'s caller guarantees that no other handle or
        // reference mutates this world's entity allocator for this handle's lifetime.
        let entity = unsafe { self.world.reserve_entity() };
        self.queue.push(SpawnCommand { entity });
        entity
    }

    /// Reserve entity + defer component insertion via Bundle.
    pub fn spawn<B: Bundle + Send + Sync>(&mut self, bundle: B) -> Entity {
        // The bundle insertion can place a reserved entity directly into its
        // final archetype, so it does not need a preceding SpawnCommand.
        // SAFETY: `Commands::new`'s caller guarantees that no other handle or
        // reference mutates this world's entity allocator for this handle's lifetime.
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
            // SAFETY: `Commands::new`'s caller guarantees that no other handle or
            // reference mutates this world's entity allocator for this handle's lifetime.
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
#[path = "command/tests.rs"]
mod tests;

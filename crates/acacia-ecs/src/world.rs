use acacia_core::__private::collections::{HashMap, HashSet};
use acacia_core::__private::sync::Mutex;
use alloc::{collections::VecDeque, format, string::String, sync::Arc, vec, vec::Vec};
use core::alloc::Layout;
use core::ops::Deref;
use core::sync::atomic::{AtomicU32, Ordering};

use smallvec::SmallVec;
use uuid::Uuid;

use acacia_core::{
    ArchetypeId, CloneFn, ComponentRegistry, ComponentTypeId, DropFn, Entity, EntityMeta,
    RemovalPolicy, RequiredDefaultFn, TypedComponentTypeId,
};

use crate::archetype::Archetypes;
use crate::borrow::Borrow;
use crate::change_detection::{
    ChangeClock, ChangeCursor, ChangeRead, ChangeReader, ComponentChange, RowChange,
};
use crate::column::{ColumnRegistration, OwnedColumn};
use crate::component::Component;
use crate::event::{Event, Events};
use crate::multi_instance::MultiInstanceMap;
use crate::owned_value::OwnedValue;
use crate::resource::{Resource, Resources};

/// Type-erased hook callback that receives a mutable World reference and the
/// target entity.
type HookFn = Arc<dyn Fn(&mut World, Entity) + Send + Sync>;

/// Type-erased despawn observer. Invoked once per entity in [`World::despawn`],
/// immediately before the entity's component storage is removed, so observers
/// can still read the entity's component data. Shares [`HookFn`]'s signature.
type DespawnObserverFn = HookFn;

/// Type-erased clone observer. Invoked once per cloned entity at the end of
/// [`World::clone_single_entity`], receiving `(source, cloned)` after the
/// clone's component storage has been fully populated. Lets a higher layer
/// rewrite the clone's components -- for example, replacing a cloned script's
/// aliased managed handle with a freshly-instantiated shell.
type CloneObserverFn = Arc<dyn Fn(&mut World, Entity, Entity) + Send + Sync>;

/// Mutable access to component metadata paired with ECS column registration.
///
/// Registration methods are shadowed so metadata and the private column
/// constructor side table are updated atomically. Read-only registry operations
/// remain available through [`Deref`], while other mutations are forwarded
/// explicitly so registration cannot bypass the side table.
pub struct ComponentRegistryMut<'w> {
    registry: &'w mut ComponentRegistry,
    archetypes: &'w mut Archetypes,
}

impl ComponentRegistryMut<'_> {
    pub fn add_required<R: Default + Send + Sync + 'static>(
        &mut self,
        component_id: ComponentTypeId,
        name: &'static str,
        removal_policy: RemovalPolicy,
    ) -> bool {
        self.registry
            .add_required::<R>(component_id, name, removal_policy)
    }

    /// Add a dynamically identified required component to a registration.
    ///
    pub fn add_required_by_id(
        &mut self,
        component_id: ComponentTypeId,
        required_id: ComponentTypeId,
        name: &'static str,
        default_fn: Option<RequiredDefaultFn>,
        removal_policy: RemovalPolicy,
    ) -> bool {
        self.registry.add_required_by_id(
            component_id,
            required_id,
            name,
            default_fn,
            removal_policy,
        )
    }

    pub fn rebuild_required_by(&mut self) {
        self.registry.rebuild_required_by();
    }

    pub fn register<T: Component>(&mut self, name: &'static str) -> ComponentTypeId {
        let type_id = self.registry.register::<T>(name);
        self.archetypes
            .register_column(type_id, ColumnRegistration::typed::<T>());
        declare_enablement::<T>(self.registry, self.archetypes, type_id);
        type_id
    }

    pub fn get_or_register<T: Component>(&mut self, name: &'static str) -> ComponentTypeId {
        let type_id = self.registry.get_or_register::<T>(name);
        self.archetypes
            .register_column(type_id, ColumnRegistration::typed::<T>());
        declare_enablement::<T>(self.registry, self.archetypes, type_id);
        type_id
    }

    pub fn register_clone<T: Component + Clone>(&mut self, name: &'static str) -> ComponentTypeId {
        let type_id = self.registry.register_clone::<T>(name);
        self.archetypes
            .register_column(type_id, ColumnRegistration::typed_clonable::<T>());
        declare_enablement::<T>(self.registry, self.archetypes, type_id);
        type_id
    }

    pub fn get_or_register_clone<T: Component + Clone>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        let type_id = self.registry.get_or_register_clone::<T>(name);
        let registration = if self
            .registry
            .get(type_id)
            .expect("component was just registered")
            .clone_supported
        {
            ColumnRegistration::typed_clonable::<T>()
        } else {
            ColumnRegistration::typed::<T>()
        };
        self.archetypes.register_column(type_id, registration);
        declare_enablement::<T>(self.registry, self.archetypes, type_id);
        type_id
    }

    /// Register a dynamically identified component and its raw column factory.
    ///
    /// # Panics
    ///
    /// See [`ComponentRegistry::register_by_id`].
    pub fn register_by_id(
        &mut self,
        type_id: ComponentTypeId,
        layout: Layout,
        drop_fn: Option<DropFn>,
        clone_fn: Option<CloneFn>,
        name: &'static str,
    ) -> ComponentTypeId {
        let registration =
            ColumnRegistration::raw(type_id, layout, drop_fn.clone(), clone_fn.clone());
        self.registry
            .register_by_id(type_id, layout, drop_fn, clone_fn, name);
        self.archetypes.register_column(type_id, registration);
        type_id
    }

    pub fn register_dynamic_enablement(&mut self, type_id: ComponentTypeId) {
        self.registry.register_dynamic_enablement(type_id);
        self.archetypes.register_enablement(type_id);
    }

    pub fn register_typed_by_id<T: Clone + Send + Sync + 'static>(
        &mut self,
        type_id: ComponentTypeId,
        name: &'static str,
    ) -> ComponentTypeId {
        self.registry.register_typed_by_id::<T>(type_id, name);
        self.archetypes
            .register_column(type_id, ColumnRegistration::typed_clonable::<T>());
        type_id
    }

    /// Register a dynamic component if absent and record its raw factory.
    ///
    /// # Panics
    ///
    /// See [`ComponentRegistry::get_or_register_by_id`].
    pub fn get_or_register_by_id(
        &mut self,
        type_id: ComponentTypeId,
        layout: Layout,
        drop_fn: Option<DropFn>,
        clone_fn: Option<CloneFn>,
        name: &'static str,
    ) -> ComponentTypeId {
        let registered = self
            .registry
            .get_or_register_by_id(type_id, layout, drop_fn, clone_fn, name);
        let info = self
            .registry
            .get(registered)
            .expect("component was just registered");
        self.archetypes.register_column(
            registered,
            ColumnRegistration::raw(
                registered,
                info.layout,
                info.drop_fn.clone(),
                info.clone_fn.clone(),
            ),
        );
        registered
    }
}

/// Give a typed registration the enable track its type declares.
fn declare_enablement<T: Component>(
    registry: &mut ComponentRegistry,
    archetypes: &mut Archetypes,
    type_id: ComponentTypeId,
) {
    if T::ENABLEABLE {
        registry.register_typed_enablement(type_id);
        archetypes.register_enablement(type_id);
    }
}

impl Deref for ComponentRegistryMut<'_> {
    type Target = ComponentRegistry;

    fn deref(&self) -> &Self::Target {
        self.registry
    }
}

#[derive(Clone)]
struct ResolvedRequirement {
    type_id: ComponentTypeId,
    default_fn: RequiredDefaultFn,
}

/// A callback fired when a component is added to or removed from an entity.
pub struct ComponentHook {
    pub label: &'static str,
    pub callback: HookFn,
}

struct DeferredComponentHookBatch {
    entity: Entity,
    callbacks: Vec<HookFn>,
}

pub struct World {
    /// Per-entity metadata. Indexed by Entity::index().
    entities: Vec<EntityMeta>,
    /// Free-list of recycled entity indices. LIFO (pop from end).
    free_list: Vec<u32>,
    /// Total live entity count.
    alive_count: u32,
    /// Single source of fresh entity indices, including pending reservations.
    next_index: AtomicU32,
    /// Reservations rolled back through a shared world handle. A shared
    /// reference cannot touch `entities`, `free_list` or `alive_count`, so the
    /// release is parked here and applied by `materialize_reserved` at the next
    /// exclusive allocator entry point. Empty in the common case, and only ever
    /// locked by the shared release path -- the exclusive drain reaches the
    /// queue through `get_mut`.
    pending_reserved_releases: Mutex<Vec<Entity>>,
    /// Bidirectional Entity <-> EntityId (UUID) mapping.
    entity_ids: HashMap<Entity, Uuid>,
    id_to_entity: HashMap<Uuid, Entity>,
    /// Archetype storage.
    archetypes: Archetypes,
    /// Component type registry.
    component_registry: ComponentRegistry,
    /// Singleton resource storage.
    resources: Resources,
    /// Event queues.
    events: Events,
    /// Hooks fired when a component is added to an entity.
    on_add_hooks: HashMap<ComponentTypeId, Vec<ComponentHook>>,
    /// Hooks fired when a component is removed from an entity.
    on_remove_hooks: HashMap<ComponentTypeId, Vec<ComponentHook>>,
    deferred_component_hooks: Option<VecDeque<DeferredComponentHookBatch>>,
    /// Current hook dispatch depth (guards against infinite recursion).
    hook_depth: u32,
    /// Monotonic clock backing per-row component change versions.
    change_clock: ChangeClock,
    /// Internal readers used by direct transform propagation entry points.
    pub(crate) transform_2d_changes: ChangeReader,
    pub(crate) transform_3d_changes: ChangeReader,
    /// Pending delayed destroys: (entity, remaining_secs).
    delayed_destroys: Vec<(Entity, f32)>,
    /// Tracks dynamic ComponentTypeIds for multi-instance engine components.
    multi_instance_map: MultiInstanceMap,
    /// Observers fired once per entity in `despawn`, immediately before the
    /// entity's component storage is removed (and before the per-component
    /// `on_remove` hooks, which fire *after* removal). Every despawn path routes
    /// through `despawn`, so registering here covers direct despawns,
    /// `despawn_recursive` (fired per node), delayed destroys, and command-buffer
    /// flushes. The scripting layer registers one to run managed script teardown
    /// while the `ScriptSlot` is still readable; the UI layer hooks its
    /// `Unmounted` event here too.
    despawn_observers: Vec<DespawnObserverFn>,
    /// Entities whose despawn observers are currently running. Prevents an
    /// observer from dispatching the same entity's observers recursively.
    despawn_in_progress: HashSet<Entity>,
    /// Recent despawns, reported by [`iter_activity_changes`](Self::iter_activity_changes).
    despawn_log: activity::DespawnLog,
    /// Observers fired once per cloned entity at the end of
    /// [`clone_single_entity`](Self::clone_single_entity), after the clone's
    /// component storage is populated (with `Parent`/`Children` still unset).
    /// Receives `(source, cloned)`. The scripting layer registers one to replace
    /// a cloned `ScriptSlot`'s aliased managed handle with a fresh instance via
    /// the normal pending-attach machinery. Like `despawn_observers`, this is
    /// runtime wiring, not entity data, so it is not copied by `snapshot()`.
    clone_observers: Vec<CloneObserverFn>,
    keyed_clone_observers: HashSet<ComponentTypeId>,
    recursive_clone_scopes: Vec<HashMap<Entity, Entity>>,
    /// Monotonic counter bumped by every operation that can relocate component
    /// storage and thus invalidate a previously-handed-out raw component
    /// pointer: entity spawn, reserved-entity flush, despawn, and archetype
    /// migration (component add/remove). Growing a column reallocates it, but
    /// every column mutation flows through one of those four choke points
    /// (`push_row`/`swap_remove_row`/`transfer_row` have no other
    /// production callers), so bumping there covers growth too.
    ///
    /// This is a validity token for raw pointers cached across the FFI boundary
    /// (the script field-blob accessor): a holder re-fetches whenever the epoch
    /// it captured no longer matches [`structural_epoch`](Self::structural_epoch).
    /// It deliberately does NOT move on pure component-value writes (in-place
    /// overwrites) or reads, since those never relocate storage. Bumping is
    /// conservative by design -- a spurious bump only costs a cheap re-fetch,
    /// whereas a missed bump would be a use-after-free.
    structural_epoch: u64,
}

mod activity;
mod clone;
mod component;
mod dynamic;
mod enable;
mod entity;
mod instances;
pub use instances::InstanceBytes;
mod removal;
mod reserve;
mod resources;
mod structural;

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/world/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/world/structural_tests/mod.rs"]
mod structural_tests;

#[cfg(test)]
#[path = "tests/world/ownership_tests/mod.rs"]
mod ownership_tests;

#[cfg(test)]
#[path = "tests/world/despawn_safety_tests/mod.rs"]
mod despawn_safety_tests;

#[cfg(test)]
#[path = "tests/world/occupancy_tests/mod.rs"]
mod occupancy_tests;

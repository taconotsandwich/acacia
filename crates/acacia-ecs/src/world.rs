use std::alloc::Layout;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Deref;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use smallvec::SmallVec;
use uuid::Uuid;

use acacia_core::{
    ArchetypeId, ComponentRegistry, ComponentTypeId, Entity, EntityMeta, RemovalPolicy,
    TypedComponentTypeId,
};

use crate::archetype::Archetypes;
use crate::change_detection::{
    ChangeClock, ChangeCursor, ChangeRead, ChangeReader, ComponentChange, RowChange,
};
use crate::column::{ColumnRegistration, OwnedColumn};
use crate::event::{Event, Events};
use crate::multi_instance::MultiInstanceMap;
use crate::owned_value::OwnedErasedValue;
use crate::resource::{Resource, Resources};

/// Type-erased hook callback that receives a mutable World reference and the
/// target entity.
type HookFn = Arc<dyn Fn(&mut World, Entity) + Send + Sync>;

/// Type-erased despawn observer. Invoked once per entity in [`World::despawn`],
/// immediately before the entity's component storage is removed, so observers
/// can still read the entity's component data. Shares [`HookFn`]'s signature.
type DespawnObserverFn = HookFn;

struct DespawnScopeGuard {
    world: *mut World,
    entity: Entity,
}

impl Drop for DespawnScopeGuard {
    fn drop(&mut self) {
        // SAFETY: the guard is created from the active `World::despawn`
        // borrow and cannot outlive that call.
        unsafe {
            (*self.world).despawn_in_progress.remove(&self.entity);
        }
    }
}

/// Type-erased clone observer. Invoked once per cloned entity at the end of
/// [`World::clone_single_entity`], receiving `(source, cloned)` after the
/// clone's component storage has been fully populated. Lets a higher layer
/// rewrite the clone's components -- for example, replacing a cloned script's
/// aliased managed handle with a freshly-instantiated shell.
type CloneObserverFn = Arc<dyn Fn(&mut World, Entity, Entity) + Send + Sync>;

/// Type-erased default-value factory used by the requirement system.
type DefaultFn = Arc<dyn Fn(&mut Vec<u8>) + Send + Sync>;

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
    /// # Safety
    ///
    /// The caller must uphold [`ComponentRegistry::add_required_by_id`]'s
    /// complete contract.
    pub unsafe fn add_required_by_id(
        &mut self,
        component_id: ComponentTypeId,
        required_id: ComponentTypeId,
        name: &'static str,
        default_fn: Option<DefaultFn>,
        removal_policy: RemovalPolicy,
    ) -> bool {
        // SAFETY: the caller supplies the required-component representation
        // contract.
        unsafe {
            self.registry.add_required_by_id(
                component_id,
                required_id,
                name,
                default_fn,
                removal_policy,
            )
        }
    }

    pub fn rebuild_required_by(&mut self) {
        self.registry.rebuild_required_by();
    }

    pub fn register<T: Send + Sync + 'static>(&mut self, name: &'static str) -> ComponentTypeId {
        let type_id = self.registry.register::<T>(name);
        self.archetypes
            .register_column(type_id, ColumnRegistration::typed::<T>());
        type_id
    }

    pub fn get_or_register<T: Send + Sync + 'static>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        let type_id = self.registry.get_or_register::<T>(name);
        self.archetypes
            .register_column(type_id, ColumnRegistration::typed::<T>());
        type_id
    }

    pub fn register_clone<T: Clone + Send + Sync + 'static>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        let type_id = self.registry.register_clone::<T>(name);
        self.archetypes
            .register_column(type_id, ColumnRegistration::typed_clonable::<T>());
        type_id
    }

    pub fn get_or_register_clone<T: Clone + Send + Sync + 'static>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        let type_id = self.registry.get_or_register_clone::<T>(name);
        let registration = if self
            .registry
            .get(type_id)
            .expect("component was just registered")
            .clone_fn
            .is_some()
        {
            ColumnRegistration::typed_clonable::<T>()
        } else {
            ColumnRegistration::typed::<T>()
        };
        self.archetypes.register_column(type_id, registration);
        type_id
    }

    /// Register a dynamically identified component and its raw column factory.
    ///
    /// # Safety
    ///
    /// The caller must uphold [`ComponentRegistry::register_by_id`]'s complete
    /// representation and glue contract.
    pub unsafe fn register_by_id(
        &mut self,
        type_id: ComponentTypeId,
        layout: Layout,
        drop_fn: Option<unsafe fn(*mut u8)>,
        clone_fn: Option<unsafe fn(*const u8, *mut u8)>,
        name: &'static str,
    ) -> ComponentTypeId {
        // SAFETY: the caller supplies the registry representation contract.
        unsafe {
            self.registry
                .register_by_id(type_id, layout, drop_fn, clone_fn, name)
        };
        self.archetypes.register_column(
            type_id,
            ColumnRegistration::raw(type_id, layout, drop_fn, clone_fn),
        );
        type_id
    }

    /// Register a dynamic component if absent and record its raw factory.
    ///
    /// # Safety
    ///
    /// The caller must uphold
    /// [`ComponentRegistry::get_or_register_by_id`]'s complete contract.
    pub unsafe fn get_or_register_by_id(
        &mut self,
        type_id: ComponentTypeId,
        layout: Layout,
        drop_fn: Option<unsafe fn(*mut u8)>,
        clone_fn: Option<unsafe fn(*const u8, *mut u8)>,
        name: &'static str,
    ) -> ComponentTypeId {
        // SAFETY: the caller supplies the registry representation contract.
        let registered = unsafe {
            self.registry
                .get_or_register_by_id(type_id, layout, drop_fn, clone_fn, name)
        };
        assert!(
            self.registry
                .get(registered)
                .expect("component was just registered")
                .byte_accessible,
            "dynamic registration collided with a statically typed component"
        );
        let info = self
            .registry
            .get(registered)
            .expect("component was just registered");
        self.archetypes.register_column(
            registered,
            ColumnRegistration::raw(registered, info.layout, info.drop_fn, info.clone_fn),
        );
        registered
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
    default_fn: DefaultFn,
}

/// A borrowed, type-erased component value supplied by a typed bundle.
///
/// The caller relinquishes ownership before [`World::insert_bundle_components`]
/// so transferred values remain singly owned if insertion unwinds.
#[derive(Clone, Copy)]
pub(crate) struct BundleComponent {
    pub(crate) type_id: ComponentTypeId,
    pub(crate) data: *const u8,
    data_len: usize,
}

impl BundleComponent {
    pub(crate) fn new<T: 'static>(value: &T) -> Self {
        Self {
            type_id: ComponentTypeId::of::<T>(),
            data: value as *const T as *const u8,
            data_len: std::mem::size_of::<T>(),
        }
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        // SAFETY: bundle components are constructed from a live typed borrow or
        // by the validated unsafe dynamic-bundle entry point.
        unsafe { std::slice::from_raw_parts(self.data, self.data_len) }
    }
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

struct ComponentHookDeferralGuard {
    world: *mut World,
    armed: bool,
}

impl Drop for ComponentHookDeferralGuard {
    fn drop(&mut self) {
        if self.armed {
            // SAFETY: the guard cannot outlive the exclusive `World` borrow
            // used to create it, and only resets transaction-local state.
            unsafe {
                (*self.world).deferred_component_hooks = None;
            }
        }
    }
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

#[forbid(unsafe_code)]
mod clone;
mod component;
mod dynamic;
mod entity;
mod instances;
#[forbid(unsafe_code)]
mod removal;
#[forbid(unsafe_code)]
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
#[path = "world/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "world/structural_tests.rs"]
mod structural_tests;

#[cfg(test)]
#[path = "world/ownership_tests.rs"]
mod ownership_tests;

#[cfg(test)]
#[path = "world/despawn_safety_tests.rs"]
mod despawn_safety_tests;

#[cfg(test)]
#[path = "world/occupancy_tests.rs"]
mod occupancy_tests;

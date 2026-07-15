use std::collections::{HashMap, HashSet, VecDeque};
use std::ptr;
use std::sync::Arc;

use smallvec::SmallVec;
use uuid::Uuid;

use acacia_core::{
    ArchetypeId, ComponentInfo, ComponentRegistry, ComponentTypeId, Entity, EntityMeta,
    RemovalPolicy, TypedComponentTypeId,
};

use crate::archetype::Archetypes;
use crate::blob_vec::BlobVec;
use crate::change_detection::{
    ChangeClock, ChangeCursor, ChangeRead, ChangeReader, ComponentChange, RowChange,
};
use crate::event::{Event, Events};
use crate::multi_instance::MultiInstanceMap;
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
}

impl BundleComponent {
    pub(crate) fn new<T: 'static>(value: &T) -> Self {
        Self {
            type_id: ComponentTypeId::of::<T>(),
            data: value as *const T as *const u8,
        }
    }
}

/// A callback fired when a component is added to or removed from an entity.
pub struct ComponentHook {
    pub label: &'static str,
    pub callback: HookFn,
}

pub struct World {
    /// Per-entity metadata. Indexed by Entity::index().
    entities: Vec<EntityMeta>,
    /// Free-list of recycled entity indices. LIFO (pop from end).
    free_list: Vec<u32>,
    /// Total live entity count.
    alive_count: u32,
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
    /// (`push_row`/`swap_remove_row`/`swap_remove_row_forget` have no other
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

impl World {
    // ------------------------------------------------------------------
    // Construction
    // ------------------------------------------------------------------

    pub fn new() -> Self {
        let archetypes = Archetypes::new();
        Self {
            entities: Vec::new(),
            free_list: Vec::new(),
            alive_count: 0,
            entity_ids: HashMap::new(),
            id_to_entity: HashMap::new(),
            archetypes,
            component_registry: ComponentRegistry::new(),
            resources: Resources::new(),
            events: Events::new(),
            on_add_hooks: HashMap::new(),
            on_remove_hooks: HashMap::new(),
            hook_depth: 0,
            change_clock: ChangeClock::new(),
            transform_2d_changes: ChangeReader::from_start(),
            transform_3d_changes: ChangeReader::from_start(),
            delayed_destroys: Vec::new(),
            multi_instance_map: MultiInstanceMap::new(),
            despawn_observers: Vec::new(),
            despawn_in_progress: HashSet::new(),
            clone_observers: Vec::new(),
            keyed_clone_observers: HashSet::new(),
            recursive_clone_scopes: Vec::new(),
            structural_epoch: 0,
        }
    }

    // ------------------------------------------------------------------
    // Structural epoch
    // ------------------------------------------------------------------

    /// Current structural epoch: a monotonic counter bumped whenever component
    /// storage may have moved (spawn, reserved-entity flush, despawn, or
    /// archetype migration from a component add/remove).
    ///
    /// A raw component pointer obtained while the epoch had some value `e`
    /// remains valid only while [`structural_epoch`](Self::structural_epoch)
    /// still returns `e`. Holders of such pointers (notably the script
    /// field-blob accessor across the FFI boundary) must compare against this
    /// and re-fetch on any change. The value never decreases within a single
    /// live world.
    #[inline]
    pub fn structural_epoch(&self) -> u64 {
        self.structural_epoch
    }

    /// Bump the structural epoch. Called from the narrow set of methods that
    /// relocate component storage. Saturating so the counter can never wrap
    /// back onto a value a stale pointer might still be holding.
    #[inline]
    fn bump_structural_epoch(&mut self) {
        self.structural_epoch = self.structural_epoch.saturating_add(1);
    }

    // ------------------------------------------------------------------
    // Entity management
    // ------------------------------------------------------------------

    /// Allocate a new entity. Recycled slots are reused via LIFO free-list.
    pub fn spawn(&mut self) -> Entity {
        let entity = if let Some(index) = self.free_list.pop() {
            let meta = &mut self.entities[index as usize];
            // Generation was already bumped by despawn; reuse it.
            meta.alive = true;
            meta.archetype_id = ArchetypeId::EMPTY;
            meta.row = 0;
            Entity::new(index, meta.generation)
        } else {
            let index = self.entities.len() as u32;
            let meta = EntityMeta {
                generation: 1,
                alive: true,
                archetype_id: ArchetypeId::EMPTY,
                row: 0,
            };
            self.entities.push(meta);
            Entity::new(index, 1)
        };

        // Push into the empty archetype with no component data.
        let row = unsafe {
            // SAFETY: no component data pointers -- the empty archetype has zero columns.
            self.archetypes
                .get_mut(ArchetypeId::EMPTY)
                .push_row(entity, &[], &[])
        };
        self.entities[entity.index() as usize].row = row as u32;

        self.alive_count += 1;
        // Pushing into an archetype column may reallocate it, invalidating any
        // outstanding raw component pointer.
        self.bump_structural_epoch();
        entity
    }

    /// Reserve an entity handle without inserting into any archetype.
    /// The entity is marked alive (generation set, alive_count incremented)
    /// so `is_alive(e)` returns true immediately. Archetype insertion
    /// happens when `flush_reserved_entity` is called.
    pub fn reserve_entity(&mut self) -> Entity {
        let entity = if let Some(index) = self.free_list.pop() {
            let meta = &mut self.entities[index as usize];
            meta.alive = true;
            meta.archetype_id = ArchetypeId::EMPTY;
            meta.row = u32::MAX;
            Entity::new(index, meta.generation)
        } else {
            let index = self.entities.len() as u32;
            let meta = EntityMeta {
                generation: 1,
                alive: true,
                archetype_id: ArchetypeId::EMPTY,
                row: u32::MAX,
            };
            self.entities.push(meta);
            Entity::new(index, 1)
        };
        self.alive_count += 1;
        entity
    }

    /// Reserve an entity handle via raw pointer, without creating `&mut World`.
    ///
    /// This accesses only the entity allocator fields (`entities`, `free_list`,
    /// `alive_count`) through raw pointer field projection, avoiding the creation
    /// of an intermediate `&mut World` reference.
    ///
    /// # Safety
    ///
    /// - `ptr` must point to a valid, initialized `World`.
    /// - The caller must ensure no other reference to the entity allocator
    ///   fields exists concurrently.
    pub(crate) unsafe fn reserve_entity_raw(ptr: *mut World) -> Entity {
        let free_list = &mut (*ptr).free_list;
        let entities = &mut (*ptr).entities;
        let alive_count = &mut (*ptr).alive_count;

        let entity = if let Some(index) = free_list.pop() {
            let meta = &mut entities[index as usize];
            meta.alive = true;
            meta.archetype_id = ArchetypeId::EMPTY;
            meta.row = u32::MAX;
            Entity::new(index, meta.generation)
        } else {
            let index = entities.len() as u32;
            let meta = EntityMeta {
                generation: 1,
                alive: true,
                archetype_id: ArchetypeId::EMPTY,
                row: u32::MAX,
            };
            entities.push(meta);
            Entity::new(index, 1)
        };
        *alive_count += 1;
        entity
    }

    /// Insert a previously reserved entity into the empty archetype.
    /// Called during a command flush. No-op if already flushed.
    pub fn flush_reserved_entity(&mut self, entity: Entity) {
        if !self.is_alive(entity) {
            return;
        }
        let meta = self.entities[entity.index() as usize];
        if meta.row != u32::MAX {
            return;
        }
        let row = unsafe {
            self.archetypes
                .get_mut(ArchetypeId::EMPTY)
                .push_row(entity, &[], &[])
        };
        self.entities[entity.index() as usize].row = row as u32;
        // Deferred archetype insertion: the column push may reallocate.
        self.bump_structural_epoch();
    }

    /// Destroy an entity. Returns true if the entity was alive and is now despawned.
    ///
    /// The swap-remove and archetype removal happen first, then on_remove hooks
    /// fire. Hooks cannot read the despawned entity's component data -- this is
    /// intentional per spec.
    pub fn despawn(&mut self, entity: Entity) -> bool {
        if !self.is_alive(entity) {
            return false;
        }
        if !self.despawn_in_progress.insert(entity) {
            return false;
        }
        let _scope = DespawnScopeGuard {
            world: self,
            entity,
        };

        // Fire despawn observers while the entity's component storage is still
        // intact, so an observer (e.g. the scripting layer's script teardown)
        // can read component data before it is removed. This is the single choke
        // point every despawn flows through: direct despawn, `despawn_recursive`
        // (once per node), delayed-destroy ticks, and command-buffer flushes.
        self.fire_despawn_observers(entity);

        // An observer may have already despawned this entity -- for instance by
        // flushing a deferred command that targeted it. If so, there is nothing
        // left to remove.
        if !self.is_alive(entity) {
            return true;
        }

        self.cleanup_hierarchy_references_for_despawn(entity);

        let meta = self.entities[entity.index() as usize];
        let archetype_id = meta.archetype_id;
        let row = meta.row;

        // Collect component types before removal so we can fire hooks after.
        let component_types = if row != u32::MAX {
            self.archetypes.get(archetype_id).component_types().to_vec()
        } else {
            Vec::new()
        };

        // Fire on_remove hooks for multi-instance extras BEFORE cleanup.
        // This ensures hook_ids can still resolve base types.
        let extra_base_types = self.multi_instance_map.entity_base_types(entity).to_vec();
        if !extra_base_types.is_empty() {
            self.fire_on_remove_hooks(entity, &extra_base_types);
        }

        // Clean up multi-instance side-table (drops extra instance data).
        self.multi_instance_map.remove_entity(entity);

        // If the entity was reserved but not yet flushed (sentinel row),
        // skip the archetype swap-remove -- it was never inserted.
        if row != u32::MAX {
            let swapped = self
                .archetypes
                .get_mut(archetype_id)
                .swap_remove_row(row as usize);
            if let Some(moved_entity) = swapped {
                // The entity that was in the last row got swapped into `row`.
                self.entities[moved_entity.index() as usize].row = row;
            }
        }

        // Remove UUID mapping if present.
        if let Some(uuid) = self.entity_ids.remove(&entity) {
            self.id_to_entity.remove(&uuid);
        }

        // Bump generation to invalidate outstanding handles.
        {
            let meta = &mut self.entities[entity.index() as usize];
            meta.generation += 1;
            meta.alive = false;
            meta.archetype_id = ArchetypeId::EMPTY;
            meta.row = u32::MAX;
        }

        // Recycle the index.
        self.free_list.push(entity.index());

        self.alive_count -= 1;

        // The swap-remove above relocated the formerly-last row into the freed
        // slot, moving that entity's component bytes and invalidating any raw
        // pointer to them. Bump here, on the branch that actually mutated the
        // columns (the early return above covers the observer-already-despawned
        // case, whose nested despawn bumped on its own).
        self.bump_structural_epoch();

        // Fire on_remove hooks AFTER the swap-remove. The entity's component
        // data is no longer accessible -- this is intentional per spec.
        if !component_types.is_empty() {
            self.fire_on_remove_hooks(entity, &component_types);
        }

        true
    }

    /// Register a delayed destroy. Called by the `DespawnDelayed` command.
    pub fn push_delayed_destroy(&mut self, entity: Entity, delay_secs: f32) {
        self.delayed_destroys.push((entity, delay_secs));
    }

    /// Tick all pending delayed destroys by `delta_secs`. Entities whose
    /// timers reach zero are despawned immediately.
    pub fn tick_delayed_destroys(&mut self, delta_secs: f32) {
        let mut i = 0;
        while i < self.delayed_destroys.len() {
            self.delayed_destroys[i].1 -= delta_secs;
            if self.delayed_destroys[i].1 <= 0.0 {
                let (entity, _) = self.delayed_destroys.swap_remove(i);
                self.despawn(entity);
            } else {
                i += 1;
            }
        }
    }

    /// Check whether `entity` refers to a currently-alive entity.
    pub fn is_alive(&self, entity: Entity) -> bool {
        let index = entity.index() as usize;
        if index >= self.entities.len() {
            return false;
        }
        let meta = self.entities[index];
        meta.alive && meta.generation == entity.generation()
    }

    pub(crate) fn is_despawning(&self, entity: Entity) -> bool {
        self.despawn_in_progress.contains(&entity)
    }

    /// Return the number of live entities.
    pub fn alive_count(&self) -> u32 {
        self.alive_count
    }

    /// Iterate over all currently-alive entities.
    pub fn all_entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.entities
            .iter()
            .enumerate()
            .filter_map(move |(index, meta)| {
                if !meta.alive {
                    return None;
                }
                Some(Entity::new(index as u32, meta.generation))
            })
    }

    // ------------------------------------------------------------------
    // EntityId (UUID) management
    // ------------------------------------------------------------------

    /// Assign a new UUID v4 to an entity and store the bidirectional mapping.
    pub fn assign_id(&mut self, entity: Entity) -> Uuid {
        let id = Uuid::new_v4();
        self.entity_ids.insert(entity, id);
        self.id_to_entity.insert(id, entity);
        id
    }

    /// Look up the entity associated with a UUID.
    pub fn lookup_by_id(&self, id: Uuid) -> Option<Entity> {
        self.id_to_entity.get(&id).copied()
    }

    /// Assign a caller-provided UUID to an entity.
    ///
    /// # Panics
    ///
    /// Panics if the UUID is already in use or the entity is not alive.
    pub fn assign_specific_id(&mut self, entity: Entity, id: Uuid) {
        assert!(self.is_alive(entity), "entity is not alive");
        assert!(!self.id_to_entity.contains_key(&id), "UUID already in use");
        self.entity_ids.insert(entity, id);
        self.id_to_entity.insert(id, entity);
    }

    /// Return the UUID assigned to an entity, if any.
    pub fn get_entity_id(&self, entity: Entity) -> Option<Uuid> {
        self.entity_ids.get(&entity).copied()
    }

    // ------------------------------------------------------------------
    // Component registration
    // ------------------------------------------------------------------

    /// Register a component type. Returns the ComponentTypeId (idempotent).
    pub fn register_component<T: 'static>(&mut self, name: &'static str) -> ComponentTypeId {
        self.component_registry.get_or_register::<T>(name)
    }

    /// Register a `Clone + 'static` component type, storing clone glue so
    /// that `snapshot()` can deep-clone its columns. Returns the
    /// `ComponentTypeId` (idempotent).
    pub fn register_clonable_component<T: Clone + 'static>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        self.component_registry.get_or_register_clone::<T>(name)
    }

    // ------------------------------------------------------------------
    // Component hooks
    // ------------------------------------------------------------------

    /// Register a hook that fires when a component of the given type is added.
    pub fn on_add(&mut self, type_id: ComponentTypeId, hook: ComponentHook) {
        self.on_add_hooks.entry(type_id).or_default().push(hook);
    }

    /// Register a hook that fires when a component of the given type is removed.
    pub fn on_remove(&mut self, type_id: ComponentTypeId, hook: ComponentHook) {
        self.on_remove_hooks.entry(type_id).or_default().push(hook);
    }

    // ------------------------------------------------------------------
    // Despawn observers
    // ------------------------------------------------------------------

    /// Register a despawn observer.
    ///
    /// The observer fires once per entity inside [`despawn`](Self::despawn),
    /// immediately *before* the entity's component storage is removed, so it can
    /// still read the entity's component data. Because every despawn path routes
    /// through `despawn`, the observer also fires for the root and each
    /// descendant of a recursive despawn, for delayed-destroy ticks, and for
    /// command-buffer flushes.
    ///
    /// The observer receives `&mut World` and may enqueue further work or mutate
    /// other entities, but it must not synchronously re-despawn the *same*
    /// entity; deferring such structural mutations (and flushing them after the
    /// callback returns) is the caller's responsibility.
    pub fn register_despawn_observer(
        &mut self,
        observer: impl Fn(&mut World, Entity) + Send + Sync + 'static,
    ) {
        self.despawn_observers.push(Arc::new(observer));
    }

    /// Fire all registered despawn observers for `entity`.
    ///
    /// The `Arc` handles are cloned before firing so that a despawn re-entered
    /// from within an observer (for example while flushing deferred commands)
    /// still sees the full observer set.
    fn fire_despawn_observers(&mut self, entity: Entity) {
        if self.despawn_observers.is_empty() {
            return;
        }
        let observers = self.despawn_observers.clone();
        for observer in &observers {
            observer(self, entity);
        }
    }

    // ------------------------------------------------------------------
    // Clone observers
    // ------------------------------------------------------------------

    /// Register a clone observer.
    ///
    /// The observer fires once per cloned entity at the end of
    /// [`clone_single_entity`](Self::clone_single_entity), receiving
    /// `(source, cloned)`. At that point the clone's component storage is fully
    /// populated (except `Parent`/`Children`, which the hierarchy layer rebuilds
    /// afterwards), so the observer may read or rewrite the clone's components.
    ///
    /// Observers receive `&mut World` and may mutate the clone (or other
    /// entities), but must not synchronously re-clone the same entity.
    pub fn register_clone_observer(
        &mut self,
        observer: impl Fn(&mut World, Entity, Entity) + Send + Sync + 'static,
    ) {
        self.clone_observers.push(Arc::new(observer));
    }

    pub fn register_clone_observer_once(
        &mut self,
        key: ComponentTypeId,
        observer: impl Fn(&mut World, Entity, Entity) + Send + Sync + 'static,
    ) {
        if self.keyed_clone_observers.insert(key) {
            self.clone_observers.push(Arc::new(observer));
        }
    }

    pub fn current_recursive_clone_target(&self, source: Entity) -> Option<Entity> {
        self.recursive_clone_scopes
            .last()
            .and_then(|scope| scope.get(&source).copied())
    }

    pub(crate) fn begin_recursive_clone_scope(&mut self) {
        self.recursive_clone_scopes.push(HashMap::new());
    }

    pub(crate) fn end_recursive_clone_scope(&mut self) {
        self.recursive_clone_scopes
            .pop()
            .expect("recursive clone scope stack must not underflow");
    }

    fn record_recursive_clone(&mut self, source: Entity, cloned: Entity) {
        let Some(scope) = self.recursive_clone_scopes.last_mut() else {
            return;
        };
        assert!(
            scope.insert(source, cloned).is_none(),
            "one recursive clone scope cannot clone the same source entity twice"
        );
    }

    /// Fire all registered clone observers for `(source, cloned)`.
    ///
    /// The `Arc` handles are cloned before firing so that a clone re-entered from
    /// within an observer still sees the full observer set.
    fn fire_clone_observers(&mut self, source: Entity, cloned: Entity) {
        if self.clone_observers.is_empty() {
            return;
        }
        let observers = self.clone_observers.clone();
        for observer in &observers {
            observer(self, source, cloned);
        }
    }

    // ------------------------------------------------------------------
    // Component CRUD
    // ------------------------------------------------------------------

    /// Add (or overwrite) a component value on an entity.
    ///
    /// # Panics
    ///
    /// Panics if the entity is not alive or if the component type has not been
    /// registered.
    pub fn add_component<T: 'static>(&mut self, entity: Entity, value: T) {
        assert!(self.is_alive(entity), "entity is not alive");

        let type_id = ComponentTypeId::of::<T>();
        assert!(
            self.component_registry.get(type_id).is_some(),
            "component type not registered"
        );

        let meta = self.entities[entity.index() as usize];
        let archetype_id = meta.archetype_id;
        let row = meta.row as usize;

        // If the archetype already has this component, overwrite in-place.
        if self.archetypes.get(archetype_id).has_component(type_id) {
            let change = self.change_clock.next();
            let table = self.archetypes.get_mut(archetype_id);
            let col = table.get_column_mut(type_id).expect("column must exist");
            let dst = col.get_mut(row);
            // SAFETY: dst points to a valid, initialised T in the column.
            // We drop the old value and write the new one.
            unsafe {
                ptr::drop_in_place(dst as *mut T);
                ptr::write(dst as *mut T, value);
            }
            table.mark_changed(type_id, row, change);
            return;
        }

        // Structural move: entity gains a new component type.
        let value_ptr = &value as *const T as *const u8;

        // Resolve required components.
        let required = self.resolve_requirements(entity, type_id);

        // Generate default bytes for each required component.
        let mut default_buffers: Vec<Vec<u8>> = Vec::new();
        let mut extra_components: Vec<(ComponentTypeId, *const u8)> = vec![(type_id, value_ptr)];

        for req in &required {
            let mut buf = Vec::new();
            (req.default_fn)(&mut buf);
            default_buffers.push(buf);
        }

        // Build pointers into the buffers (must be done after all buffers are allocated).
        for (req, buf) in required.iter().zip(default_buffers.iter()) {
            extra_components.push((req.type_id, buf.as_ptr()));
        }

        // Determine target archetype containing old + primary + requirements.
        let all_new_types: Vec<ComponentTypeId> =
            extra_components.iter().map(|(tid, _)| *tid).collect();
        let target_id = self.find_or_create_add_target(archetype_id, &all_new_types, true);

        self.move_entity_to_archetype(
            entity,
            archetype_id,
            row as u32,
            target_id,
            &extra_components,
            Some(self.change_clock.next()),
        );

        // We copied the bytes out of `value` manually; prevent double-drop.
        std::mem::forget(value);

        // Fire on_add hooks: primary first, then requirements.
        let mut hook_types = vec![type_id];
        hook_types.extend(required.iter().map(|req| req.type_id));
        self.fire_on_add_hooks(entity, &hook_types);
    }

    /// Insert all values from one typed bundle with at most one archetype
    /// transition. The caller must relinquish ownership of the source values
    /// before this method runs.
    ///
    /// Hook dispatch is deliberately separate so a hook can panic or re-enter
    /// the world only after storage ownership has transferred.
    ///
    /// # Safety
    ///
    /// Every `data` pointer must reference a live, fully initialized value of
    /// the registered type identified by `type_id`. A type may occur only once.
    pub(crate) unsafe fn insert_bundle_components(
        &mut self,
        entity: Entity,
        components: &[BundleComponent],
    ) -> SmallVec<[ComponentTypeId; 16]> {
        assert!(self.is_alive(entity), "entity is not alive");
        assert!(!components.is_empty(), "bundle must not be empty");

        for (index, component) in components.iter().enumerate() {
            assert!(
                !components[..index]
                    .iter()
                    .any(|earlier| earlier.type_id == component.type_id),
                "bundle contains the same component type more than once"
            );
            assert!(
                self.component_registry.get(component.type_id).is_some(),
                "component type not registered"
            );
        }

        let meta = self.entities[entity.index() as usize];
        let old_archetype_id = meta.archetype_id;
        let old_row = meta.row;
        let old_types: Vec<ComponentTypeId> = self
            .archetypes
            .get(old_archetype_id)
            .component_types()
            .to_vec();
        let mut present: SmallVec<[ComponentTypeId; 32]> = old_types.iter().copied().collect();
        let mut new_types: SmallVec<[ComponentTypeId; 16]> = SmallVec::new();
        let mut required_defaults: SmallVec<[ResolvedRequirement; 8]> = SmallVec::new();
        let mut hook_types: SmallVec<[ComponentTypeId; 16]> = SmallVec::new();

        // Simulate the tuple's previous left-to-right insertion semantics while
        // only calculating storage once. An explicit value later in the bundle
        // replaces a default introduced by an earlier requirement.
        for component in components {
            if present.contains(&component.type_id) {
                continue;
            }

            present.push(component.type_id);
            new_types.push(component.type_id);
            hook_types.push(component.type_id);

            let has_requirements = self
                .component_registry
                .get(component.type_id)
                .is_some_and(|info| !info.required_components.is_empty());
            if !has_requirements {
                continue;
            }

            let present_set: HashSet<ComponentTypeId> = present.iter().copied().collect();
            let required = self.resolve_requirements_from_types(&present_set, component.type_id);
            for requirement in required {
                if present.contains(&requirement.type_id) {
                    continue;
                }
                present.push(requirement.type_id);
                new_types.push(requirement.type_id);
                hook_types.push(requirement.type_id);
                required_defaults.push(requirement);
            }
        }

        // A bundle containing only existing component types is a set of
        // in-place overwrites and does not invalidate unrelated pointers.
        if new_types.is_empty() {
            assert_ne!(old_row, u32::MAX, "reserved entity has no component row");
            let change = self.change_clock.next();
            let replaced = unsafe {
                self.replace_existing_bundle_components(
                    old_archetype_id,
                    old_row,
                    &old_types,
                    components,
                    change,
                )
            };
            drop(replaced);
            return hook_types;
        }

        let change = self.change_clock.next();

        // Materialize requirement defaults only when no explicit bundle value
        // supersedes them. The buffers retain the moved bytes until the final
        // archetype row has been written.
        let mut default_buffers: SmallVec<[(ComponentTypeId, Vec<u8>); 8]> = SmallVec::new();
        for requirement in &required_defaults {
            if components
                .iter()
                .any(|component| component.type_id == requirement.type_id)
            {
                continue;
            }
            let mut buffer = Vec::new();
            (requirement.default_fn)(&mut buffer);
            let expected_size = self
                .component_registry
                .get(requirement.type_id)
                .expect("required component registered")
                .layout
                .size();
            assert_eq!(
                buffer.len(),
                expected_size,
                "required component default produced the wrong byte length"
            );
            default_buffers.push((requirement.type_id, buffer));
        }

        let mut extra_components: SmallVec<[(ComponentTypeId, *const u8); 16]> =
            SmallVec::with_capacity(components.len() + default_buffers.len());
        extra_components.extend(
            components
                .iter()
                .filter(|component| !old_types.contains(&component.type_id))
                .map(|component| (component.type_id, component.data)),
        );
        extra_components.extend(
            default_buffers
                .iter()
                .map(|(type_id, buffer)| (*type_id, buffer.as_ptr())),
        );

        let target_id = self.find_or_create_add_target(old_archetype_id, &new_types, false);

        // Replace existing values in place before the move. The move then
        // carries their original Added cursor and this new Changed cursor into
        // the destination archetype instead of misclassifying replacements as
        // newly added components.
        let replaced = if old_row == u32::MAX {
            SmallVec::new()
        } else {
            unsafe {
                self.replace_existing_bundle_components(
                    old_archetype_id,
                    old_row,
                    &old_types,
                    components,
                    change,
                )
            }
        };

        self.move_entity_to_archetype(
            entity,
            old_archetype_id,
            old_row,
            target_id,
            &extra_components,
            Some(change),
        );

        drop(replaced);

        hook_types
    }

    unsafe fn replace_existing_bundle_components(
        &mut self,
        archetype_id: ArchetypeId,
        row: u32,
        existing_types: &[ComponentTypeId],
        components: &[BundleComponent],
        change: ChangeCursor,
    ) -> SmallVec<[BlobVec; 8]> {
        let mut replaced = SmallVec::new();
        for component in components {
            if !existing_types.contains(&component.type_id) {
                continue;
            }

            let info = self
                .component_registry
                .get(component.type_id)
                .expect("registered component");
            let layout = info.layout;
            let drop_fn = info.drop_fn;
            let table = self.archetypes.get_mut(archetype_id);
            let destination = table
                .get_column_mut(component.type_id)
                .expect("component column must exist")
                .get_mut(row as usize);

            let staged = drop_fn.map(|drop_fn| {
                let mut old = BlobVec::new(layout, Some(drop_fn), None);
                unsafe { old.push(destination) };
                old
            });
            unsafe {
                ptr::copy_nonoverlapping(component.data, destination, layout.size());
            }
            if let Some(old) = staged {
                replaced.push(old);
            }
            table.mark_changed(component.type_id, row as usize, change);
        }
        replaced
    }

    /// Finish a successful bulk bundle insertion after its source values have
    /// transferred ownership to the world.
    pub(crate) fn finish_bundle_insert(&mut self, entity: Entity, hook_types: &[ComponentTypeId]) {
        self.fire_on_add_hooks(entity, hook_types);
    }

    /// Remove a component from an entity. Returns true if the component was
    /// present and removed.
    pub fn remove_component<T: 'static>(&mut self, entity: Entity) -> bool {
        if !self.is_alive(entity) {
            return false;
        }

        let type_id = ComponentTypeId::of::<T>();

        let meta = self.entities[entity.index() as usize];
        let archetype_id = meta.archetype_id;
        let row = meta.row as usize;

        if !self.archetypes.get(archetype_id).has_component(type_id) {
            return false;
        }

        // Check removal guards.
        let cascade_ids = match self.check_removal_guards(entity, type_id) {
            Ok(ids) => ids,
            Err(_) => return false,
        };

        // Determine target archetype (without the removed component).
        let target_id =
            if let Some(cached) = self.archetypes.find_remove_target(archetype_id, type_id) {
                cached
            } else {
                let old_types = self.archetypes.get(archetype_id).component_types().to_vec();
                let infos: Vec<(ComponentTypeId, ComponentInfo)> = old_types
                    .iter()
                    .filter(|tid| **tid != type_id)
                    .map(|tid| {
                        let src = self.component_registry.get(*tid).expect("registered");
                        (
                            *tid,
                            ComponentInfo {
                                type_id: src.type_id,
                                layout: src.layout,
                                drop_fn: src.drop_fn,
                                clone_fn: src.clone_fn,
                                name: src.name,
                                required_components: Vec::new(),
                            },
                        )
                    })
                    .collect();
                let refs: Vec<(ComponentTypeId, &ComponentInfo)> =
                    infos.iter().map(|(tid, ci)| (*tid, ci)).collect();
                let target = self.archetypes.get_or_insert(&refs);
                self.archetypes
                    .cache_remove_edge(archetype_id, type_id, target);
                target
            };

        // Drop the component being removed before the move.
        {
            let col = self
                .archetypes
                .get_mut(archetype_id)
                .get_column_mut(type_id)
                .expect("column must exist");
            let ptr = col.get_mut(row);
            // SAFETY: ptr points to a valid, initialised T.
            unsafe {
                ptr::drop_in_place(ptr as *mut T);
            }
        }

        self.move_entity_to_archetype(entity, archetype_id, row as u32, target_id, &[], None);

        // If the base component had multi-instance extras, drop them all.
        // The base is being removed so extras must go too.
        if self.multi_instance_map.extra_count(entity, type_id) > 0 {
            // Fire on_remove hooks for extras before cleanup. We use the base
            // type_id since extras share the same hook registrations.
            self.fire_on_remove_hooks(entity, &[type_id]);
            // Drop extra instance data (BlobVec handles drop_fn).
            while self.multi_instance_map.extra_count(entity, type_id) > 0 {
                self.multi_instance_map.remove_extra(entity, type_id, 0);
            }
        }

        // Fire on_remove hook for the primary component.
        self.fire_on_remove_hooks(entity, &[type_id]);

        // Cascade: remove dependent components.
        for dep_tid in cascade_ids {
            self.remove_component_by_id(entity, dep_tid).ok();
        }

        true
    }

    /// Get a shared reference to a component on an entity.
    pub fn get_component<T: 'static>(&self, entity: Entity) -> Option<&T> {
        if !self.is_alive(entity) {
            return None;
        }

        let type_id = ComponentTypeId::of::<T>();
        self.get_component_by_id(entity, type_id)
    }

    /// Get a shared reference using a previously-hoisted typed component id.
    pub fn get_component_with_id<T: 'static>(
        &self,
        entity: Entity,
        type_id: TypedComponentTypeId<T>,
    ) -> Option<&T> {
        self.get_component_by_id(entity, type_id.raw())
    }

    pub(crate) fn get_component_by_id<T: 'static>(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<&T> {
        if !self.is_alive(entity) {
            return None;
        }

        let meta = self.entities[entity.index() as usize];
        let table = self.archetypes.get(meta.archetype_id);
        let col = table.get_column(type_id)?;
        let ptr = col.get(meta.row as usize);
        // SAFETY: the BlobVec owns the data, which is valid and initialised as
        // T. The returned reference borrows &self so the data cannot be moved
        // or freed while the reference is live.
        Some(unsafe { &*(ptr as *const T) })
    }

    /// Get an exclusive reference to a component on an entity.
    pub fn get_component_mut<T: 'static>(&mut self, entity: Entity) -> Option<&mut T> {
        if !self.is_alive(entity) {
            return None;
        }

        let type_id = ComponentTypeId::of::<T>();
        let meta = self.entities[entity.index() as usize];
        if !self
            .archetypes
            .get(meta.archetype_id)
            .has_component(type_id)
        {
            return None;
        }
        let change = self.change_clock.next();
        let table = self.archetypes.get_mut(meta.archetype_id);
        table.mark_changed(type_id, meta.row as usize, change);
        let col = table
            .get_column_mut(type_id)
            .expect("component column was checked above");
        let ptr = col.get_mut(meta.row as usize);
        // SAFETY: same reasoning as get_component; we hold &mut self so
        // exclusive access is guaranteed.
        Some(unsafe { &mut *(ptr as *mut T) })
    }

    // ------------------------------------------------------------------
    // Accessors
    // ------------------------------------------------------------------

    pub fn archetypes(&self) -> &Archetypes {
        &self.archetypes
    }

    pub(crate) unsafe fn archetypes_raw(world: *const World) -> *const Archetypes {
        unsafe { std::ptr::addr_of!((*world).archetypes) }
    }

    /// Return the raw `EntityMeta` for an entity (archetype id + row).
    ///
    /// # Panics
    ///
    /// Panics if the entity index is out of range (i.e. the entity was never
    /// allocated). Call `is_alive` first if the entity may be dead.
    #[inline]
    #[cfg(test)]
    pub(crate) fn entity_meta(&self, entity: Entity) -> acacia_core::EntityMeta {
        self.entities[entity.index() as usize]
    }

    /// Check whether an entity has a component of the given type by dynamic id.
    /// Returns false if the entity is not alive or the component is not present.
    pub fn has_component_by_id(&self, entity: Entity, type_id: ComponentTypeId) -> bool {
        if !self.is_alive(entity) {
            return false;
        }
        let meta = self.entities[entity.index() as usize];
        self.archetypes
            .get(meta.archetype_id)
            .has_component(type_id)
    }

    /// Return a raw pointer to a dynamically identified component.
    ///
    /// The pointer remains valid only while the world has not undergone a
    /// structural mutation that can move component storage.
    pub fn get_component_ptr_by_id(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<*const u8> {
        if !self.is_alive(entity) {
            return None;
        }
        let meta = self.entities[entity.index() as usize];
        let column = self.archetypes.get(meta.archetype_id).get_column(type_id)?;
        Some(column.get(meta.row as usize))
    }

    /// Copy the raw bytes of a component into the caller-supplied buffer.
    ///
    /// Returns `Some(component_size)` on success, `None` if the entity is dead,
    /// the component is absent, or the type is unregistered.
    ///
    /// # Safety
    ///
    /// `out_buf` must point to at least `buf_len` writable bytes where
    /// `buf_len >= component_size`.
    pub unsafe fn get_component_bytes_by_id(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
        out_buf: *mut u8,
        buf_len: usize,
    ) -> Option<usize> {
        if !self.is_alive(entity) {
            return None;
        }
        let info = self.component_registry.get(type_id)?;
        let comp_size = info.layout.size();
        let meta = self.entities[entity.index() as usize];
        let col = self.archetypes.get(meta.archetype_id).get_column(type_id)?;
        if buf_len < comp_size {
            return None;
        }
        let src_ptr = col.get(meta.row as usize);
        unsafe { ptr::copy_nonoverlapping(src_ptr, out_buf, comp_size) };
        Some(comp_size)
    }

    /// Add (or overwrite) a component value on an entity using a raw pointer and
    /// dynamic component type id.
    ///
    /// # Safety
    ///
    /// `data` must point to `data_len` bytes of valid, properly-initialized
    /// component data matching the layout registered for `type_id`.
    pub unsafe fn add_component_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        data: *const u8,
        data_len: usize,
    ) -> Result<(), &'static str> {
        if !self.is_alive(entity) {
            return Err("entity is dead");
        }

        let info = match self.component_registry.get(type_id) {
            Some(i) => i,
            None => return Err("component type not registered"),
        };

        if data_len != info.layout.size() {
            return Err("data size mismatch");
        }

        let meta = self.entities[entity.index() as usize];
        let archetype_id = meta.archetype_id;
        let row = meta.row as usize;

        if self.archetypes.get(archetype_id).has_component(type_id) {
            let drop_fn = self
                .component_registry
                .get(type_id)
                .expect("registered")
                .drop_fn;
            let change = self.change_clock.next();
            let table = self.archetypes.get_mut(archetype_id);
            let col = table.get_column_mut(type_id).expect("column must exist");
            let slot = col.get_mut(row);
            if let Some(f) = drop_fn {
                unsafe { f(slot) };
            }
            unsafe { ptr::copy_nonoverlapping(data, slot, data_len) };
            table.mark_changed(type_id, row, change);
            return Ok(());
        }

        // Resolve required components.
        let required = self.resolve_requirements(entity, type_id);

        // Generate default bytes for each required component.
        let mut default_buffers: Vec<Vec<u8>> = Vec::new();
        let mut extra_components: Vec<(ComponentTypeId, *const u8)> = vec![(type_id, data)];

        for req in &required {
            let mut buf = Vec::new();
            (req.default_fn)(&mut buf);
            default_buffers.push(buf);
        }

        // Build pointers into the buffers.
        for (req, buf) in required.iter().zip(default_buffers.iter()) {
            extra_components.push((req.type_id, buf.as_ptr()));
        }

        // Determine target archetype containing old + primary + requirements.
        let all_new_types: Vec<ComponentTypeId> =
            extra_components.iter().map(|(tid, _)| *tid).collect();
        let target_id = self.find_or_create_add_target(archetype_id, &all_new_types, true);

        self.move_entity_to_archetype(
            entity,
            archetype_id,
            row as u32,
            target_id,
            &extra_components,
            Some(self.change_clock.next()),
        );

        // Fire on_add hooks: primary first, then requirements.
        let mut hook_types = vec![type_id];
        hook_types.extend(required.iter().map(|req| req.type_id));
        self.fire_on_add_hooks(entity, &hook_types);

        Ok(())
    }

    /// Add or overwrite a type-erased component batch with at most one
    /// archetype transition.
    ///
    /// Validation completes before any component is mutated. Sources with drop
    /// glue must already have been placed in [`std::mem::ManuallyDrop`] (or
    /// otherwise had their ownership relinquished) before this method is
    /// called. On a validation error, the caller may reclaim them. Once storage
    /// transfer begins, the world owns them even if an add hook unwinds.
    ///
    /// # Safety
    ///
    /// Each pointer must reference a live, properly initialized value matching
    /// its registered component type and byte length. Component types must be
    /// unique within the batch. A source with drop glue must not be dropped by
    /// the caller during or after this call unless it returns `Err`. Source
    /// pointers must not point into this world's component storage or overlap
    /// one another.
    pub unsafe fn add_components_by_id(
        &mut self,
        entity: Entity,
        components: &[(ComponentTypeId, *const u8, usize)],
    ) -> Result<(), &'static str> {
        if !self.is_alive(entity) {
            return Err("entity is dead");
        }
        if components.is_empty() {
            return Err("component batch is empty");
        }
        for (index, (type_id, data, data_len)) in components.iter().copied().enumerate() {
            if components[..index]
                .iter()
                .any(|(earlier, _, _)| *earlier == type_id)
            {
                return Err("component type appears more than once");
            }
            let Some(info) = self.component_registry.get(type_id) else {
                return Err("component type not registered");
            };
            if data_len != info.layout.size() {
                return Err("data size mismatch");
            }
            if data.is_null() {
                return Err("component data pointer is null");
            }
        }

        let bundle: SmallVec<[BundleComponent; 8]> = components
            .iter()
            .map(|(type_id, data, _)| BundleComponent {
                type_id: *type_id,
                data: *data,
            })
            .collect();
        let hook_types = unsafe { self.insert_bundle_components(entity, &bundle) };
        self.finish_bundle_insert(entity, &hook_types);
        Ok(())
    }

    /// Return a mutable raw pointer to a component on an entity, identified
    /// by dynamic component type id. Returns `None` if the entity is dead or
    /// does not have the component.
    ///
    /// # Safety
    ///
    /// The returned pointer is valid for the lifetime of `&mut self`. The
    /// caller must write only data compatible with the registered layout.
    pub unsafe fn get_component_ptr_mut_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<*mut u8> {
        if !self.is_alive(entity) {
            return None;
        }
        let meta = self.entities[entity.index() as usize];
        if !self
            .archetypes
            .get(meta.archetype_id)
            .has_component(type_id)
        {
            return None;
        }
        let change = self.change_clock.next();
        let table = self.archetypes.get_mut(meta.archetype_id);
        table.mark_changed(type_id, meta.row as usize, change);
        let col = table
            .get_column_mut(type_id)
            .expect("component column was checked above");
        Some(col.get_mut(meta.row as usize))
    }

    /// Remove a component from an entity by dynamic component type id.
    ///
    /// Returns `Ok(true)` if the component was present and removed,
    /// `Ok(false)` if the component was not present, or `Err` if the entity is
    /// dead.
    pub fn remove_component_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Result<bool, &'static str> {
        self.remove_component_by_id_internal(entity, type_id, false)
    }

    /// Remove multiple component types with one archetype transition.
    ///
    /// Requirement policies are resolved against the prospective final
    /// component set before storage is changed. Duplicate and absent type ids
    /// are ignored. The returned count includes components reached through a
    /// cascade policy.
    pub fn remove_components_by_id(
        &mut self,
        entity: Entity,
        type_ids: &[ComponentTypeId],
    ) -> Result<usize, &'static str> {
        if !self.is_alive(entity) {
            return Err("entity is dead");
        }
        if type_ids.is_empty() {
            return Ok(0);
        }

        let meta = self.entities[entity.index() as usize];
        let present_types = self
            .archetypes
            .get(meta.archetype_id)
            .component_types()
            .to_vec();
        let removed_types = self.plan_component_batch_removal(&present_types, type_ids)?;
        if removed_types.is_empty() {
            return Ok(0);
        }

        let target = self.find_or_create_batch_remove_target(meta.archetype_id, &removed_types);
        let mut removed_values: SmallVec<[BlobVec; 8]> = SmallVec::new();
        for &type_id in &removed_types {
            let info = self
                .component_registry
                .get(type_id)
                .expect("registered component");
            let pointer = self
                .archetypes
                .get_mut(meta.archetype_id)
                .get_column_mut(type_id)
                .expect("component column must exist")
                .get_mut(meta.row as usize);
            let mut staged = BlobVec::new(info.layout, info.drop_fn, None);
            unsafe { staged.push(pointer) };
            removed_values.push(staged);
        }

        self.move_entity_to_archetype(entity, meta.archetype_id, meta.row, target, &[], None);
        drop(removed_values);

        for &type_id in &removed_types {
            if self.multi_instance_map.extra_count(entity, type_id) > 0 {
                self.fire_on_remove_hooks(entity, &[type_id]);
                while self.multi_instance_map.extra_count(entity, type_id) > 0 {
                    self.multi_instance_map.remove_extra(entity, type_id, 0);
                }
            }
            self.fire_on_remove_hooks(entity, &[type_id]);
        }

        Ok(removed_types.len())
    }

    pub(crate) fn force_remove_component_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Result<bool, &'static str> {
        self.remove_component_by_id_internal(entity, type_id, true)
    }

    fn remove_component_by_id_internal(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        force_cascade_dependents: bool,
    ) -> Result<bool, &'static str> {
        if !self.is_alive(entity) {
            return Err("entity is dead");
        }

        let meta = self.entities[entity.index() as usize];
        let archetype_id = meta.archetype_id;
        let row = meta.row as usize;

        if !self.archetypes.get(archetype_id).has_component(type_id) {
            return Ok(false);
        }

        let cascade_ids = if force_cascade_dependents {
            self.component_registry
                .required_by(type_id)
                .iter()
                .copied()
                .filter(|dependent| self.has_component_by_id(entity, *dependent))
                .collect()
        } else {
            self.check_removal_guards(entity, type_id)?
        };

        let target_id =
            if let Some(cached) = self.archetypes.find_remove_target(archetype_id, type_id) {
                cached
            } else {
                let old_types = self.archetypes.get(archetype_id).component_types().to_vec();
                let infos: Vec<(ComponentTypeId, ComponentInfo)> = old_types
                    .iter()
                    .filter(|tid| **tid != type_id)
                    .map(|tid| {
                        let src = self.component_registry.get(*tid).expect("registered");
                        (
                            *tid,
                            ComponentInfo {
                                type_id: src.type_id,
                                layout: src.layout,
                                drop_fn: src.drop_fn,
                                clone_fn: src.clone_fn,
                                name: src.name,
                                required_components: Vec::new(),
                            },
                        )
                    })
                    .collect();
                let refs: Vec<(ComponentTypeId, &ComponentInfo)> =
                    infos.iter().map(|(tid, ci)| (*tid, ci)).collect();
                let target = self.archetypes.get_or_insert(&refs);
                self.archetypes
                    .cache_remove_edge(archetype_id, type_id, target);
                target
            };

        {
            let drop_fn = self
                .component_registry
                .get(type_id)
                .expect("registered")
                .drop_fn;
            let col = self
                .archetypes
                .get_mut(archetype_id)
                .get_column_mut(type_id)
                .expect("column must exist");
            let ptr = col.get_mut(row);
            if let Some(f) = drop_fn {
                unsafe { f(ptr) };
            }
        }

        self.move_entity_to_archetype(entity, archetype_id, row as u32, target_id, &[], None);

        // Fire on_remove hook.
        self.fire_on_remove_hooks(entity, &[type_id]);

        // A hook may despawn the entity or restore the removed requirement
        // (for example by reparenting during hierarchy cleanup). In either
        // case the precomputed dependent cascade no longer applies.
        if !self.is_alive(entity) || self.has_component_by_id(entity, type_id) {
            return Ok(true);
        }

        // Cascade: remove dependent components.
        for dep_tid in cascade_ids {
            self.remove_component_by_id_internal(entity, dep_tid, force_cascade_dependents)
                .ok();
        }

        Ok(true)
    }

    pub fn component_registry(&self) -> &ComponentRegistry {
        &self.component_registry
    }

    pub fn component_registry_mut(&mut self) -> &mut ComponentRegistry {
        &mut self.component_registry
    }

    /// Iterate all `(Entity, *const u8)` pairs across every archetype that
    /// contains a column for the given `ComponentTypeId`.
    ///
    /// # Safety
    ///
    /// The returned pointers are valid for reads of `component_info.layout.size()`
    /// bytes for the lifetime of the shared borrow on `self`. The caller must
    /// not mutate the world while iterating.
    pub fn iter_component_by_id(
        &self,
        type_id: ComponentTypeId,
    ) -> impl Iterator<Item = (Entity, *const u8)> + '_ {
        self.archetypes.tables_iter().flat_map(move |table| {
            let col = match table.get_column(type_id) {
                Some(c) => c,
                None => return Vec::new(),
            };
            let entities = table.entities();
            (0..table.len())
                .map(|row| (entities[row], col.get(row)))
                .collect::<Vec<_>>()
        })
    }

    /// Iterate all `(Entity, *mut u8)` pairs across every archetype that
    /// contains a column for the given `ComponentTypeId`.
    ///
    /// # Safety
    ///
    /// The returned pointers are valid for writes of `component_info.layout.size()`
    /// bytes for the lifetime of the exclusive borrow on `self`. The caller
    /// must not hold multiple mutable pointers to the same slot simultaneously.
    pub fn iter_component_by_id_mut(&mut self, type_id: ComponentTypeId) -> Vec<(Entity, *mut u8)> {
        let mut result = Vec::new();
        let change = self.change_clock.next();
        for table in self.archetypes.tables_iter_mut() {
            let entities: Vec<Entity> = table.entities().to_vec();
            if !table.has_component(type_id) {
                continue;
            }
            for row in 0..entities.len() {
                table.mark_changed(type_id, row, change);
            }
            let col = table
                .get_column_mut(type_id)
                .expect("component column was checked above");
            for (row, &entity) in entities.iter().enumerate() {
                result.push((entity, col.get_mut(row)));
            }
        }
        result
    }

    pub fn resources(&self) -> &Resources {
        &self.resources
    }

    pub fn resources_mut(&mut self) -> &mut Resources {
        &mut self.resources
    }

    pub(crate) unsafe fn resources_raw(world: *const World) -> *const Resources {
        unsafe { std::ptr::addr_of!((*world).resources) }
    }

    pub(crate) unsafe fn resources_raw_mut(world: *mut World) -> *mut Resources {
        unsafe { std::ptr::addr_of_mut!((*world).resources) }
    }

    pub fn events(&self) -> &Events {
        &self.events
    }

    pub fn events_mut(&mut self) -> &mut Events {
        &mut self.events
    }

    pub(crate) unsafe fn events_raw(world: *const World) -> *const Events {
        unsafe { std::ptr::addr_of!((*world).events) }
    }

    pub(crate) unsafe fn events_raw_mut(world: *mut World) -> *mut Events {
        unsafe { std::ptr::addr_of_mut!((*world).events) }
    }

    // ------------------------------------------------------------------
    // Resources
    // ------------------------------------------------------------------

    pub fn insert_resource<R: Resource>(&mut self, resource: R) {
        self.resources.insert(resource);
    }

    /// Insert a cloneable resource. The resource will be deep-cloned when
    /// `snapshot()` is called. Use this for lightweight value-type resources
    /// that should survive undo/redo snapshots.
    pub fn insert_resource_cloneable<R: Resource + Clone>(&mut self, resource: R) {
        self.resources.insert_cloneable(resource);
    }

    /// Get a shared reference to a resource. Panics if not present.
    pub fn resource<R: Resource>(&self) -> &R {
        self.resources
            .get::<R>()
            .unwrap_or_else(|| panic!("resource {} not found", std::any::type_name::<R>()))
    }

    /// Get an exclusive reference to a resource. Panics if not present.
    pub fn resource_mut<R: Resource>(&mut self) -> &mut R {
        self.resources
            .get_mut::<R>()
            .unwrap_or_else(|| panic!("resource {} not found", std::any::type_name::<R>()))
    }

    pub fn get_resource<R: Resource>(&self) -> Option<&R> {
        self.resources.get::<R>()
    }

    pub fn get_resource_mut<R: Resource>(&mut self) -> Option<&mut R> {
        self.resources.get_mut::<R>()
    }

    pub fn remove_resource<R: Resource>(&mut self) -> Option<R> {
        self.resources.remove::<R>()
    }

    // ------------------------------------------------------------------
    // Events
    // ------------------------------------------------------------------

    pub fn register_event<E: Event>(&mut self) {
        self.events.register::<E>();
    }

    pub fn send_event<E: Event>(&mut self, event: E) {
        self.events.send(event);
    }

    pub fn read_events<E: Event>(&self) -> Option<&[E]> {
        self.events.read::<E>()
    }

    pub fn swap_events(&mut self) {
        self.events.swap_all();
    }

    // ------------------------------------------------------------------
    // Commands
    // ------------------------------------------------------------------

    /// Flush a single command queue against the world.
    pub fn flush_command_queue(&mut self, queue: &mut crate::command::CommandQueue) -> bool {
        queue.apply(self)
    }

    pub fn change_cursor(&self) -> ChangeCursor {
        self.change_clock.current()
    }

    pub fn change_read(&self, reader: &ChangeReader) -> ChangeRead {
        ChangeRead::new(reader.cursor(), self.change_cursor())
    }

    pub fn iter_component_changes_by_id(
        &self,
        type_id: ComponentTypeId,
        read: ChangeRead,
    ) -> impl Iterator<Item = ComponentChange> + '_ {
        self.archetypes
            .tables_iter()
            .filter(move |table| table.has_component(type_id))
            .flat_map(move |table| {
                table
                    .component_change_candidate_chunks(type_id, read)
                    .into_iter()
                    .flatten()
                    .flat_map(move |rows| {
                        rows.filter_map(move |row| {
                            let added = table.row_added_since(type_id, row, read);
                            let changed = table.row_changed_since(type_id, row, read);
                            (added || changed).then(|| ComponentChange {
                                entity: table.entity_at(row),
                                added,
                                changed,
                            })
                        })
                    })
            })
    }

    pub fn component_change_by_id(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
        read: ChangeRead,
    ) -> Option<ComponentChange> {
        if !self.is_alive(entity) {
            return None;
        }
        let meta = self.entities[entity.index() as usize];
        let table = self.archetypes.get(meta.archetype_id);
        if !table.has_component(type_id) {
            return None;
        }
        let row = meta.row as usize;
        let added = table.row_added_since(type_id, row, read);
        let changed = table.row_changed_since(type_id, row, read);
        Some(ComponentChange {
            entity,
            added,
            changed,
        })
    }

    pub(crate) fn next_change_cursor(&self) -> ChangeCursor {
        self.change_clock.next()
    }

    // ------------------------------------------------------------------
    // Private helpers
    // ------------------------------------------------------------------

    /// Move an entity between archetypes, optionally adding extra components.
    ///
    /// `extra_components`: a slice of (type_id, ptr) pairs for components
    /// being added that are NOT in the old archetype.
    fn move_entity_to_archetype(
        &mut self,
        entity: Entity,
        old_archetype_id: ArchetypeId,
        old_row: u32,
        new_archetype_id: ArchetypeId,
        extra_components: &[(ComponentTypeId, *const u8)],
        added_cursor: Option<ChangeCursor>,
    ) {
        if old_row == u32::MAX {
            let added = added_cursor.expect("reserved components require an addition cursor");
            let change_data: SmallVec<[(ComponentTypeId, RowChange); 16]> = extra_components
                .iter()
                .map(|(type_id, _)| {
                    (
                        *type_id,
                        RowChange {
                            added,
                            changed: ChangeCursor::START,
                        },
                    )
                })
                .collect();
            let new_row = unsafe {
                // SAFETY: a reserved entity has no retained columns, so the
                // caller supplies every initialized value in the target row.
                self.archetypes.get_mut(new_archetype_id).push_row(
                    entity,
                    extra_components,
                    &change_data,
                )
            };
            let meta = &mut self.entities[entity.index() as usize];
            meta.archetype_id = new_archetype_id;
            meta.row = new_row as u32;
            self.bump_structural_epoch();
            return;
        }

        // Collect the target archetype's component types.
        let target_types: Vec<ComponentTypeId> = self
            .archetypes
            .get(new_archetype_id)
            .component_types()
            .to_vec();

        // Buffer component data: for each component in the target archetype,
        // copy the raw bytes into a temporary Vec<u8>.
        let mut buffered: Vec<(ComponentTypeId, Vec<u8>, RowChange)> =
            Vec::with_capacity(target_types.len());

        for &tid in &target_types {
            // Check if this component is provided as an extra.
            if let Some((_, extra_ptr)) = extra_components.iter().find(|(etid, _)| *etid == tid) {
                let info = self.component_registry.get(tid).expect("registered");
                let size = info.layout.size();
                let mut buf = vec![0u8; size];
                // SAFETY: extra_ptr is a valid pointer to a T provided by
                // the caller; we copy its bytes into the temp buffer.
                unsafe {
                    ptr::copy_nonoverlapping(*extra_ptr, buf.as_mut_ptr(), size);
                }
                buffered.push((
                    tid,
                    buf,
                    RowChange {
                        added: added_cursor.expect("new components require an addition cursor"),
                        changed: ChangeCursor::START,
                    },
                ));
                continue;
            }

            // Copy from old archetype column.
            let info = self.component_registry.get(tid).expect("registered");
            let size = info.layout.size();
            let mut buf = vec![0u8; size];
            let col = self
                .archetypes
                .get(old_archetype_id)
                .get_column(tid)
                .expect("old archetype must have this column");
            let src = col.get(old_row as usize);
            // SAFETY: src points to a valid, initialised value in the old
            // column. We copy the bytes into the temp buffer.
            unsafe {
                ptr::copy_nonoverlapping(src, buf.as_mut_ptr(), size);
            }
            let change = self
                .archetypes
                .get(old_archetype_id)
                .row_change(tid, old_row as usize)
                .expect("old archetype must have change state for this column");
            buffered.push((tid, buf, change));
        }

        // Use swap_remove_row_forget: the bytes have already been copied to
        // `buffered` (or were dropped by the caller in the skip case), so we
        // must not run drop_fn again.
        let swapped = self
            .archetypes
            .get_mut(old_archetype_id)
            .swap_remove_row_forget(old_row as usize);
        if let Some(moved_entity) = swapped {
            self.entities[moved_entity.index() as usize].row = old_row;
        }

        // Push to new archetype.
        let component_data: Vec<(ComponentTypeId, *const u8)> = buffered
            .iter()
            .map(|(tid, buf, _)| (*tid, buf.as_ptr()))
            .collect();
        let change_data: Vec<(ComponentTypeId, RowChange)> = buffered
            .iter()
            .map(|(tid, _, change)| (*tid, *change))
            .collect();
        let new_row = unsafe {
            // SAFETY: each pointer in component_data points to a valid
            // buffer of the correct size for the corresponding column.
            self.archetypes.get_mut(new_archetype_id).push_row(
                entity,
                &component_data,
                &change_data,
            )
        };

        // Update entity metadata.
        let meta = &mut self.entities[entity.index() as usize];
        meta.archetype_id = new_archetype_id;
        meta.row = new_row as u32;

        // This is the sole funnel for component add/remove (both the typed and
        // by-id paths route here for the structural case; the in-place overwrite
        // paths return before reaching it). It moved the entity's bytes out of
        // the old column and into the new one, and the swap-remove also shifted
        // another entity's row -- both invalidate outstanding raw pointers.
        self.bump_structural_epoch();
    }

    /// Walk the requirement graph starting from `primary_type_id` and return
    /// the additional requirement edges that need to be added. Does NOT include
    /// the primary. Handles cycles via a visited set seeded with the entity's
    /// current component types.
    ///
    /// Only requirements with a default factory can be materialized by this
    /// API. The returned default function is always taken from the exact edge
    /// that caused the requirement, so two different components can require the
    /// same target component with different defaults deterministically.
    fn resolve_requirements(
        &self,
        entity: Entity,
        primary_type_id: ComponentTypeId,
    ) -> Vec<ResolvedRequirement> {
        let meta = self.entities[entity.index() as usize];
        let current_types = self.archetypes.get(meta.archetype_id).component_types();
        let present: HashSet<ComponentTypeId> = current_types.iter().copied().collect();
        self.resolve_requirements_from_types(&present, primary_type_id)
    }

    /// Resolve requirements against a prospective component set. This lets a
    /// bundle account for requirements introduced by earlier tuple members
    /// without moving the entity through intermediate archetypes.
    fn resolve_requirements_from_types(
        &self,
        present: &HashSet<ComponentTypeId>,
        primary_type_id: ComponentTypeId,
    ) -> Vec<ResolvedRequirement> {
        let mut visited = present.clone();
        visited.insert(primary_type_id);

        let mut result = Vec::new();
        let mut queue = VecDeque::new();

        // Seed the stack with the primary's direct requirements.
        if let Some(info) = self.component_registry.get(primary_type_id) {
            for req in &info.required_components {
                if let Some(default_fn) = req.default_fn.as_ref() {
                    if !visited.contains(&req.type_id) {
                        queue.push_back(ResolvedRequirement {
                            type_id: req.type_id,
                            default_fn: Arc::clone(default_fn),
                        });
                    }
                }
            }
        }

        while let Some(resolved) = queue.pop_front() {
            if !visited.insert(resolved.type_id) {
                continue;
            }
            result.push(resolved.clone());

            // Recursively add this type's requirements.
            if let Some(info) = self.component_registry.get(resolved.type_id) {
                for req in &info.required_components {
                    if let Some(default_fn) = req.default_fn.as_ref() {
                        if !visited.contains(&req.type_id) {
                            queue.push_back(ResolvedRequirement {
                                type_id: req.type_id,
                                default_fn: Arc::clone(default_fn),
                            });
                        }
                    }
                }
            }
        }

        result
    }

    /// Find or create a target archetype that adds all `new_type_ids` to the
    /// existing archetype at `base_archetype_id`. Performs a single
    /// `get_or_insert` so only one archetype transition is needed.
    fn find_or_create_add_target(
        &mut self,
        base_archetype_id: ArchetypeId,
        new_type_ids: &[ComponentTypeId],
        cache_primary_edge: bool,
    ) -> ArchetypeId {
        let mut signature = new_type_ids.to_vec();
        signature.sort_unstable();
        signature.dedup();
        if cache_primary_edge {
            let primary = new_type_ids
                .first()
                .copied()
                .expect("component add must include at least one type");
            if let Some(target) = self.archetypes.find_add_target(base_archetype_id, primary) {
                return target;
            }
        } else if let Some(target) = self
            .archetypes
            .find_bundle_add_target(base_archetype_id, &signature)
        {
            return target;
        }

        let old_types = self
            .archetypes
            .get(base_archetype_id)
            .component_types()
            .to_vec();
        let mut all_type_ids: Vec<ComponentTypeId> = old_types.clone();
        for &tid in new_type_ids {
            if !all_type_ids.contains(&tid) {
                all_type_ids.push(tid);
            }
        }

        let infos: Vec<(ComponentTypeId, ComponentInfo)> = all_type_ids
            .iter()
            .map(|tid| {
                let src = self.component_registry.get(*tid).expect("registered");
                (
                    *tid,
                    ComponentInfo {
                        type_id: src.type_id,
                        layout: src.layout,
                        drop_fn: src.drop_fn,
                        clone_fn: src.clone_fn,
                        name: src.name,
                        required_components: Vec::new(),
                    },
                )
            })
            .collect();
        let refs: Vec<(ComponentTypeId, &ComponentInfo)> =
            infos.iter().map(|(tid, ci)| (*tid, ci)).collect();
        let target = self.archetypes.get_or_insert(&refs);

        self.archetypes
            .cache_bundle_add_edge(base_archetype_id, signature, target);

        // Cache add edge for the primary component (first in new_type_ids).
        if cache_primary_edge {
            let primary = new_type_ids
                .first()
                .copied()
                .expect("component add must include at least one type");
            self.archetypes
                .cache_add_edge(base_archetype_id, primary, target);
        }

        target
    }

    /// Check removal guards for a component being removed. Returns a list of
    /// component type ids that should be cascade-removed, or an error if
    /// removal is prevented.
    fn check_removal_guards(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Result<Vec<ComponentTypeId>, &'static str> {
        let dependents = self.component_registry.required_by(type_id);
        let mut cascade = Vec::new();

        for &dep_tid in dependents {
            if !self.has_component_by_id(entity, dep_tid) {
                continue;
            }

            // Find the removal policy: look in the dependent's required_components
            // for an entry pointing to `type_id`.
            let policy = self
                .component_registry
                .get(dep_tid)
                .and_then(|info| {
                    info.required_components
                        .iter()
                        .find(|r| r.type_id == type_id)
                        .map(|r| r.removal_policy)
                })
                .unwrap_or(RemovalPolicy::Prevent);

            match policy {
                RemovalPolicy::Prevent => {
                    let dep_name = self
                        .component_registry
                        .get(dep_tid)
                        .map_or("unknown", |i| i.name);
                    tracing::warn!("cannot remove component: required by {}", dep_name);
                    return Err("cannot remove: required by dependent component");
                }
                RemovalPolicy::Cascade => {
                    cascade.push(dep_tid);
                }
                RemovalPolicy::Warn => {
                    let dep_name = self
                        .component_registry
                        .get(dep_tid)
                        .map_or("unknown", |i| i.name);
                    tracing::warn!("removing component required by {} (Warn policy)", dep_name);
                }
            }
        }

        Ok(cascade)
    }

    fn plan_component_batch_removal(
        &self,
        present_types: &[ComponentTypeId],
        requested_types: &[ComponentTypeId],
    ) -> Result<SmallVec<[ComponentTypeId; 16]>, &'static str> {
        let present: HashSet<ComponentTypeId> = present_types.iter().copied().collect();
        let mut requested: SmallVec<[ComponentTypeId; 16]> = requested_types
            .iter()
            .copied()
            .filter(|type_id| present.contains(type_id))
            .collect();
        requested.sort_unstable();
        requested.dedup();

        let mut removed: HashSet<ComponentTypeId> = requested.iter().copied().collect();
        let mut pending: VecDeque<ComponentTypeId> = requested.iter().copied().collect();
        while let Some(required_type) = pending.pop_front() {
            let mut dependents: SmallVec<[ComponentTypeId; 8]> = self
                .component_registry
                .required_by(required_type)
                .iter()
                .copied()
                .filter(|dependent| present.contains(dependent))
                .collect();
            dependents.sort_unstable();

            for dependent in dependents {
                if removed.contains(&dependent) {
                    continue;
                }
                let policy = self
                    .component_registry
                    .get(dependent)
                    .and_then(|info| {
                        info.required_components
                            .iter()
                            .find(|requirement| requirement.type_id == required_type)
                            .map(|requirement| requirement.removal_policy)
                    })
                    .unwrap_or(RemovalPolicy::Prevent);
                if policy == RemovalPolicy::Cascade {
                    removed.insert(dependent);
                    pending.push_back(dependent);
                }
            }
        }

        let mut warned_dependents = SmallVec::<[&'static str; 8]>::new();
        for &required_type in present_types {
            if !removed.contains(&required_type) {
                continue;
            }
            let mut dependents: SmallVec<[ComponentTypeId; 8]> = self
                .component_registry
                .required_by(required_type)
                .iter()
                .copied()
                .filter(|dependent| present.contains(dependent) && !removed.contains(dependent))
                .collect();
            dependents.sort_unstable();

            for dependent in dependents {
                let policy = self
                    .component_registry
                    .get(dependent)
                    .and_then(|info| {
                        info.required_components
                            .iter()
                            .find(|requirement| requirement.type_id == required_type)
                            .map(|requirement| requirement.removal_policy)
                    })
                    .unwrap_or(RemovalPolicy::Prevent);
                let dependent_name = self
                    .component_registry
                    .get(dependent)
                    .map_or("unknown", |info| info.name);
                match policy {
                    RemovalPolicy::Prevent => {
                        tracing::warn!("cannot remove component: required by {}", dependent_name);
                        return Err("cannot remove: required by dependent component");
                    }
                    RemovalPolicy::Warn => warned_dependents.push(dependent_name),
                    RemovalPolicy::Cascade => {}
                }
            }
        }

        for dependent_name in warned_dependents {
            tracing::warn!(
                "removing component required by {} (Warn policy)",
                dependent_name
            );
        }

        Ok(present_types
            .iter()
            .copied()
            .filter(|type_id| removed.contains(type_id))
            .collect())
    }

    fn find_or_create_batch_remove_target(
        &mut self,
        source: ArchetypeId,
        removed_types: &[ComponentTypeId],
    ) -> ArchetypeId {
        if removed_types.len() == 1 {
            if let Some(target) = self.archetypes.find_remove_target(source, removed_types[0]) {
                return target;
            }
        } else if let Some(target) = self
            .archetypes
            .find_bundle_remove_target(source, removed_types)
        {
            return target;
        }

        let retained_types: SmallVec<[ComponentTypeId; 16]> = self
            .archetypes
            .get(source)
            .component_types()
            .iter()
            .copied()
            .filter(|type_id| !removed_types.contains(type_id))
            .collect();
        let infos: SmallVec<[(ComponentTypeId, ComponentInfo); 16]> = retained_types
            .iter()
            .map(|type_id| {
                let source = self
                    .component_registry
                    .get(*type_id)
                    .expect("registered component");
                (
                    *type_id,
                    ComponentInfo {
                        type_id: source.type_id,
                        layout: source.layout,
                        drop_fn: source.drop_fn,
                        clone_fn: source.clone_fn,
                        name: source.name,
                        required_components: Vec::new(),
                    },
                )
            })
            .collect();
        let refs: SmallVec<[(ComponentTypeId, &ComponentInfo); 16]> = infos
            .iter()
            .map(|(type_id, info)| (*type_id, info))
            .collect();
        let target = self.archetypes.get_or_insert(&refs);
        if removed_types.len() == 1 {
            self.archetypes
                .cache_remove_edge(source, removed_types[0], target);
        } else {
            self.archetypes
                .cache_bundle_remove_edge(source, removed_types.to_vec(), target);
        }
        target
    }

    /// Fire on_add hooks for the given component types on an entity.
    fn fire_on_add_hooks(&mut self, entity: Entity, type_ids: &[ComponentTypeId]) {
        // Collect hooks to fire (Arc clone is cheap).
        let hooks: Vec<(ComponentTypeId, HookFn)> = type_ids
            .iter()
            .flat_map(|tid| {
                self.on_add_hooks
                    .get(tid)
                    .into_iter()
                    .flat_map(|hooks| hooks.iter().map(|h| (*tid, h.callback.clone())))
            })
            .collect();

        if hooks.is_empty() {
            return;
        }

        self.hook_depth += 1;
        assert!(
            self.hook_depth <= 8,
            "component hook recursion limit exceeded"
        );

        for (_tid, callback) in hooks {
            callback(self, entity);
        }

        self.hook_depth -= 1;
    }

    /// Fire on_remove hooks for the given component types on an entity.
    fn fire_on_remove_hooks(&mut self, entity: Entity, type_ids: &[ComponentTypeId]) {
        let hooks: Vec<(ComponentTypeId, HookFn)> = type_ids
            .iter()
            .flat_map(|tid| {
                self.on_remove_hooks
                    .get(tid)
                    .into_iter()
                    .flat_map(|hooks| hooks.iter().map(|h| (*tid, h.callback.clone())))
            })
            .collect();

        if hooks.is_empty() {
            return;
        }

        self.hook_depth += 1;
        assert!(
            self.hook_depth <= 8,
            "component hook recursion limit exceeded"
        );

        for (_tid, callback) in hooks {
            callback(self, entity);
        }

        self.hook_depth -= 1;
    }

    // ------------------------------------------------------------------
    // Multi-instance components
    // ------------------------------------------------------------------

    /// Access the multi-instance map (read-only).
    pub fn multi_instance_map(&self) -> &MultiInstanceMap {
        &self.multi_instance_map
    }

    /// Access the multi-instance map (mutable).
    pub fn multi_instance_map_mut(&mut self) -> &mut MultiInstanceMap {
        &mut self.multi_instance_map
    }

    /// Add another instance of component `T` to `entity`. If the entity has no
    /// `T` yet, this behaves like `add_component`. If it already has one or
    /// more, the extra instance is stored in a side-table (no archetype change).
    ///
    /// Returns the 0-based instance index of the newly added instance.
    pub fn add_instance<T: 'static>(&mut self, entity: Entity, value: T) -> usize {
        assert!(self.is_alive(entity), "entity is not alive");

        let base_id = ComponentTypeId::of::<T>();
        assert!(
            self.component_registry.get(base_id).is_some(),
            "component type not registered"
        );

        let meta = self.entities[entity.index() as usize];
        let archetype_id = meta.archetype_id;

        // If the entity does NOT have the base component yet, use normal add.
        if !self.archetypes.get(archetype_id).has_component(base_id) {
            self.add_component(entity, value);
            return 0;
        }

        // Entity already has the base component — store extra in side-table.
        // Ensure the type is registered with the multi-instance map.
        let base_info = self.component_registry.get(base_id).expect("registered");
        let layout = base_info.layout;
        let drop_fn = base_info.drop_fn;
        let clone_fn = base_info.clone_fn;
        self.multi_instance_map
            .register(base_id, layout, drop_fn, clone_fn);

        let value_ptr = &value as *const T as *const u8;
        // SAFETY: value_ptr points to a valid, initialised T whose layout
        // matches what we registered.
        let extra_index = unsafe {
            self.multi_instance_map
                .push_extra(entity, base_id, value_ptr)
        };
        std::mem::forget(value);

        // Fire on_add hooks for the base type so hooks see all instances.
        self.fire_on_add_hooks(entity, &[base_id]);

        // Return the overall instance index (base is 0, extras start at 1).
        extra_index + 1
    }

    /// Get all instances of component `T` on `entity`. The first element is
    /// always the base (archetype) instance. Returns an empty vec if the entity
    /// has no `T` at all.
    pub fn get_instances<T: 'static>(&self, entity: Entity) -> Vec<&T> {
        if !self.is_alive(entity) {
            return Vec::new();
        }

        let base_id = ComponentTypeId::of::<T>();
        let meta = self.entities[entity.index() as usize];
        let table = self.archetypes.get(meta.archetype_id);
        let row = meta.row as usize;

        let mut result = Vec::new();

        // Base instance from archetype.
        if let Some(col) = table.get_column(base_id) {
            let ptr = col.get(row);
            result.push(unsafe { &*(ptr as *const T) });
        } else {
            return Vec::new();
        }

        // Extra instances from side-table.
        let extra_count = self.multi_instance_map.extra_count(entity, base_id);
        for i in 0..extra_count {
            if let Some(ptr) = self.multi_instance_map.get_extra(entity, base_id, i) {
                result.push(unsafe { &*(ptr as *const T) });
            }
        }

        result
    }

    /// Remove the extra instance at `extra_index` (0-based among extras, i.e.
    /// the 2nd overall instance is extra_index 0). Returns true if removed.
    ///
    /// To remove the base (first) instance, use `remove_component::<T>()`.
    /// Note: removing the base while extras exist will also remove all extras.
    pub fn remove_instance<T: 'static>(&mut self, entity: Entity, extra_index: usize) -> bool {
        if !self.is_alive(entity) {
            return false;
        }

        let base_id = ComponentTypeId::of::<T>();
        if !self
            .multi_instance_map
            .remove_extra(entity, base_id, extra_index)
        {
            return false;
        }

        // Fire on_remove hooks for the base type.
        self.fire_on_remove_hooks(entity, &[base_id]);
        true
    }

    /// Iterate all instances of `T` across all entities. Yields
    /// `(Entity, &T)` for every instance (base + extras).
    pub fn iter_all_instances<T: 'static>(&self) -> Vec<(Entity, &T)> {
        let base_id = ComponentTypeId::of::<T>();
        let mut result = Vec::new();

        // Collect base instances from archetypes.
        for (entity, ptr) in self.iter_component_by_id(base_id) {
            result.push((entity, unsafe { &*(ptr as *const T) }));
        }

        // Collect extra instances from side-table.
        for (entity, blob) in self.multi_instance_map.iter_extras_for_type(base_id) {
            for i in 0..blob.len() {
                let ptr = blob.get(i);
                result.push((entity, unsafe { &*(ptr as *const T) }));
            }
        }

        result
    }

    // ------------------------------------------------------------------
    // Multi-instance components (dynamic / by-id)
    // ------------------------------------------------------------------

    /// Add another instance of a component by dynamic type id. If the entity has
    /// no base component yet, delegates to `add_component_by_id`. Returns the
    /// 0-based instance index of the newly added instance.
    ///
    /// # Safety
    ///
    /// `data` must point to `data_len` bytes of valid, properly-initialized
    /// component data matching the layout registered for `type_id`.
    pub unsafe fn add_instance_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        data: *const u8,
        data_len: usize,
    ) -> Result<usize, &'static str> {
        if !self.is_alive(entity) {
            return Err("entity is dead");
        }

        let info = match self.component_registry.get(type_id) {
            Some(i) => i,
            None => return Err("component type not registered"),
        };

        if data_len != info.layout.size() {
            return Err("data size mismatch");
        }

        let meta = self.entities[entity.index() as usize];
        let archetype_id = meta.archetype_id;

        // If the entity does NOT have the base component yet, use normal add.
        if !self.archetypes.get(archetype_id).has_component(type_id) {
            unsafe { self.add_component_by_id(entity, type_id, data, data_len)? };
            return Ok(0);
        }

        // Entity already has the base component — store extra in side-table.
        let layout = info.layout;
        let drop_fn = info.drop_fn;
        let clone_fn = info.clone_fn;
        self.multi_instance_map
            .register(type_id, layout, drop_fn, clone_fn);

        let extra_index = unsafe { self.multi_instance_map.push_extra(entity, type_id, data) };

        self.fire_on_add_hooks(entity, &[type_id]);

        Ok(extra_index + 1)
    }

    /// Get the total number of instances of a component on an entity (base + extras).
    /// Returns 0 if the entity is dead or has no such component.
    pub fn get_instance_count_by_id(&self, entity: Entity, type_id: ComponentTypeId) -> usize {
        if !self.is_alive(entity) {
            return 0;
        }
        let meta = self.entities[entity.index() as usize];
        if !self
            .archetypes
            .get(meta.archetype_id)
            .has_component(type_id)
        {
            return 0;
        }
        1 + self.multi_instance_map.extra_count(entity, type_id)
    }

    /// Read a specific instance of a component into the caller-provided buffer.
    /// Instance index 0 is the base (archetype) instance; index > 0 are extras.
    ///
    /// # Safety
    ///
    /// `out_buf` must point to at least `buf_len` writable bytes.
    pub unsafe fn get_instance_by_id(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
        instance_index: usize,
        out_buf: *mut u8,
        buf_len: usize,
    ) -> Result<(), &'static str> {
        if !self.is_alive(entity) {
            return Err("entity is dead");
        }
        let info = match self.component_registry.get(type_id) {
            Some(i) => i,
            None => return Err("component type not registered"),
        };
        let comp_size = info.layout.size();
        if buf_len < comp_size {
            return Err("buffer too small");
        }

        let meta = self.entities[entity.index() as usize];
        if !self
            .archetypes
            .get(meta.archetype_id)
            .has_component(type_id)
        {
            return Err("component not found");
        }

        if instance_index == 0 {
            // Base instance from archetype.
            let col = self
                .archetypes
                .get(meta.archetype_id)
                .get_column(type_id)
                .ok_or("component not found")?;
            let src_ptr = col.get(meta.row as usize);
            unsafe { ptr::copy_nonoverlapping(src_ptr, out_buf, comp_size) };
            Ok(())
        } else {
            // Extra instance from side-table.
            let extra_idx = instance_index - 1;
            match self
                .multi_instance_map
                .get_extra(entity, type_id, extra_idx)
            {
                Some(src_ptr) => {
                    unsafe { ptr::copy_nonoverlapping(src_ptr, out_buf, comp_size) };
                    Ok(())
                }
                None => Err("instance index out of range"),
            }
        }
    }

    /// Remove an extra instance by its extra-index (0-based among extras, so the
    /// 2nd overall instance is extra_index 0). Returns true if removed.
    pub fn remove_instance_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        extra_index: usize,
    ) -> bool {
        if !self.is_alive(entity) {
            return false;
        }
        if !self
            .multi_instance_map
            .remove_extra(entity, type_id, extra_index)
        {
            return false;
        }
        self.fire_on_remove_hooks(entity, &[type_id]);
        true
    }

    // ------------------------------------------------------------------
    // Entity cloning
    // ------------------------------------------------------------------

    /// Clone a single entity without its children. Copies authored component
    /// data while leaving hierarchy edges and inherited activity to the caller.
    pub(crate) fn clone_single_entity(&mut self, source: Entity) -> Entity {
        use crate::disable::DisabledByParent;
        use crate::hierarchy::{Children, Parent};

        let cloned = self.spawn();

        let parent_type_id = ComponentTypeId::of::<Parent>();
        let children_type_id = ComponentTypeId::of::<Children>();
        let disabled_by_parent_type_id = ComponentTypeId::of::<DisabledByParent>();

        // Get the archetype's component types for the source entity.
        let meta = self.entities[source.index() as usize];
        let component_types: Vec<ComponentTypeId> = self
            .archetypes
            .get(meta.archetype_id)
            .component_types()
            .to_vec();

        for type_id in component_types {
            // Skip hierarchy components — they'll be rebuilt.
            if type_id == parent_type_id
                || type_id == children_type_id
                || type_id == disabled_by_parent_type_id
            {
                continue;
            }

            let info = match self.component_registry.get(type_id) {
                Some(i) => i,
                None => continue,
            };
            let size = info.layout.size();
            let clone_fn = info.clone_fn;

            // Read source bytes into a temporary buffer. When the component has
            // clone glue this produces an independent deep copy (its own heap
            // allocations); otherwise it is a shallow byte copy that aliases the
            // source (correct for POD, unsound for un-glued heap-owning types --
            // the scripting layer supplies glue for its own components).
            let mut buf = vec![0u8; size];
            let src_meta = self.entities[source.index() as usize];
            let src_table = self.archetypes.get(src_meta.archetype_id);
            if let Some(col) = src_table.get_column(type_id) {
                let src_ptr = col.get(src_meta.row as usize);
                if let Some(f) = clone_fn {
                    unsafe { f(src_ptr, buf.as_mut_ptr()) };
                } else {
                    unsafe { ptr::copy_nonoverlapping(src_ptr, buf.as_mut_ptr(), size) };
                }
            } else {
                continue;
            }

            // `add_component_by_id` byte-copies `buf` into the clone's column,
            // which becomes the owner of whatever the bytes point at (the cloned
            // heap for a glued type, or the aliased source heap otherwise). `buf`
            // is left holding a stale shallow copy of those same bytes, so it
            // must NOT run the component's drop glue -- doing so would free the
            // allocation the column now owns. Being a plain `Vec<u8>`, `buf`
            // frees only its own byte buffer when it drops here, which is exactly
            // the move-out semantics we want.
            unsafe {
                let _ = self.add_component_by_id(cloned, type_id, buf.as_ptr(), size);
            }
        }

        self.record_recursive_clone(source, cloned);

        // Let registered observers rewrite the freshly-populated clone (e.g. give
        // a cloned script a fresh managed shell). Hierarchy components are still
        // unset at this point; the caller rebuilds them next.
        self.fire_clone_observers(source, cloned);

        cloned
    }

    // ------------------------------------------------------------------
    // Snapshot
    // ------------------------------------------------------------------

    /// Produce a deep clone of this `World` suitable for undo/redo and editor
    /// state capture.
    ///
    /// All archetype component data is deep-cloned via each column's
    /// `clone_fn`. This panics for any component type that was not registered
    /// with a clone function (i.e. whose `ComponentInfo::clone_fn` is `None`).
    ///
    /// Resources are NOT cloned into the snapshot -- the snapshot receives a
    /// fresh empty `Resources`. This is intentional: resources often contain
    /// non-cloneable handles (GPU, script host, etc.) and should be
    /// re-populated by the caller if needed.
    ///
    /// Events are transient per-frame data, so the snapshot receives empty
    /// event queues.
    pub fn snapshot(&self) -> Self {
        Self {
            entities: self.entities.clone(),
            free_list: self.free_list.clone(),
            alive_count: self.alive_count,
            entity_ids: self.entity_ids.clone(),
            id_to_entity: self.id_to_entity.clone(),
            archetypes: self.archetypes.clone_deep(),
            component_registry: self.component_registry.clone(),
            resources: Resources::new(),
            events: Events::new(),
            on_add_hooks: HashMap::new(),
            on_remove_hooks: HashMap::new(),
            hook_depth: 0,
            change_clock: ChangeClock::from_cursor(self.change_cursor()),
            transform_2d_changes: self.transform_2d_changes,
            transform_3d_changes: self.transform_3d_changes,
            delayed_destroys: Vec::new(),
            multi_instance_map: self.multi_instance_map.clone_deep(),
            // Observers are runtime wiring (like hooks), not entity data; a
            // snapshot starts with none and is re-wired by its owner if needed.
            despawn_observers: Vec::new(),
            despawn_in_progress: HashSet::new(),
            clone_observers: Vec::new(),
            keyed_clone_observers: HashSet::new(),
            recursive_clone_scopes: Vec::new(),
            // The snapshot is a distinct set of allocations, so any raw pointer
            // into the source world is invalid against it. Carrying the source
            // epoch forward keeps the counter monotonic within this world's
            // lineage; a holder comparing a captured epoch against the snapshot
            // sees a match only if it fetched at this exact epoch, and the
            // source world has since advanced past it, so a stale pointer always
            // re-fetches. Structural ops on the snapshot advance it from here.
            structural_epoch: self.structural_epoch,
        }
    }
}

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

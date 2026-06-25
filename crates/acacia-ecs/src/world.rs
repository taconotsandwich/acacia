use std::collections::{HashMap, HashSet, VecDeque};
use std::ptr;
use std::sync::Arc;

use uuid::Uuid;

use acacia_core::{
    ArchetypeId, ComponentInfo, ComponentRegistry, ComponentTypeId, Entity, EntityMeta,
    RemovalPolicy, TypedComponentTypeId,
};

use crate::archetype::Archetypes;
use crate::change_detection::{ChangeDetection, ConsumerId};
use crate::event::{Event, Events};
use crate::multi_instance::MultiInstanceMap;
use crate::resource::{Resource, Resources};
use crate::script_host::ScriptHost;

/// Type-erased hook callback that receives a mutable World reference and the
/// target entity.
type HookFn = Arc<dyn Fn(&mut World, Entity) + Send + Sync>;

/// Type-erased default-value factory used by the requirement system.
type DefaultFn = Arc<dyn Fn(&mut Vec<u8>) + Send + Sync>;

#[derive(Clone)]
struct ResolvedRequirement {
    type_id: ComponentTypeId,
    default_fn: DefaultFn,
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
    /// Script host for C# script instances.
    script_host: ScriptHost,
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
    /// Per-consumer change detection registry.
    change_detection: ChangeDetection,
    /// Pending delayed destroys: (entity, remaining_secs).
    delayed_destroys: Vec<(Entity, f32)>,
    /// Tracks dynamic ComponentTypeIds for multi-instance engine components.
    multi_instance_map: MultiInstanceMap,
}

impl World {
    // ------------------------------------------------------------------
    // Construction
    // ------------------------------------------------------------------

    pub fn new() -> Self {
        let mut change_detection = ChangeDetection::new();
        // Register a broadcast consumer (id 0) used by ad-hoc queries and
        // `clear_change_bits()`. Systems register additional consumers.
        change_detection.register_consumer("broadcast");
        let mut archetypes = Archetypes::new();
        archetypes.grow_consumers(change_detection.consumer_count());
        Self {
            entities: Vec::new(),
            free_list: Vec::new(),
            alive_count: 0,
            entity_ids: HashMap::new(),
            id_to_entity: HashMap::new(),
            archetypes,
            component_registry: ComponentRegistry::new(),
            script_host: ScriptHost::new(),
            resources: Resources::new(),
            events: Events::new(),
            on_add_hooks: HashMap::new(),
            on_remove_hooks: HashMap::new(),
            hook_depth: 0,
            change_detection,
            delayed_destroys: Vec::new(),
            multi_instance_map: MultiInstanceMap::new(),
        }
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
                .push_row(entity, &[])
        };
        self.entities[entity.index() as usize].row = row as u32;

        self.alive_count += 1;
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
                .push_row(entity, &[])
        };
        self.entities[entity.index() as usize].row = row as u32;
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
            let table = self.archetypes.get_mut(archetype_id);
            let col = table.get_column_mut(type_id).expect("column must exist");
            let dst = col.get_mut(row);
            // SAFETY: dst points to a valid, initialised T in the column.
            // We drop the old value and write the new one.
            unsafe {
                ptr::drop_in_place(dst as *mut T);
                ptr::write(dst as *mut T, value);
            }
            // Mark dirty bits for all consumers so Changed<T> queries see the
            // overwrite as a mutation.
            if let Some(bitvecs) = table.dirty_bits_all(type_id) {
                for bv in bitvecs {
                    bv.set(row);
                }
            }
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
        let target_id = self.find_or_create_add_target(archetype_id, &all_new_types);

        self.move_entity_to_archetype(
            entity,
            archetype_id,
            row as u32,
            target_id,
            &extra_components,
        );

        // We copied the bytes out of `value` manually; prevent double-drop.
        std::mem::forget(value);

        // Fire on_add hooks: primary first, then requirements.
        let mut hook_types = vec![type_id];
        hook_types.extend(required.iter().map(|req| req.type_id));
        self.fire_on_add_hooks(entity, &hook_types);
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
                let target = self
                    .archetypes
                    .get_or_insert(&refs, self.change_detection.consumer_count());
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

        self.move_entity_to_archetype(entity, archetype_id, row as u32, target_id, &[]);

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
        let table = self.archetypes.get_mut(meta.archetype_id);
        let col = table.get_column_mut(type_id)?;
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
    pub(crate) fn entity_meta(&self, entity: Entity) -> acacia_core::EntityMeta {
        self.entities[entity.index() as usize]
    }

    pub fn script_host(&self) -> &ScriptHost {
        &self.script_host
    }

    pub fn script_host_mut(&mut self) -> &mut ScriptHost {
        &mut self.script_host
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
            let table = self.archetypes.get_mut(archetype_id);
            let col = table.get_column_mut(type_id).expect("column must exist");
            let slot = col.get_mut(row);
            if let Some(f) = drop_fn {
                unsafe { f(slot) };
            }
            unsafe { ptr::copy_nonoverlapping(data, slot, data_len) };
            // Mark dirty bits for all consumers so Changed<T> queries see the
            // overwrite as a mutation.
            if let Some(bitvecs) = table.dirty_bits_all(type_id) {
                for bv in bitvecs {
                    bv.set(row);
                }
            }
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
        let target_id = self.find_or_create_add_target(archetype_id, &all_new_types);

        self.move_entity_to_archetype(
            entity,
            archetype_id,
            row as u32,
            target_id,
            &extra_components,
        );

        // Fire on_add hooks: primary first, then requirements.
        let mut hook_types = vec![type_id];
        hook_types.extend(required.iter().map(|req| req.type_id));
        self.fire_on_add_hooks(entity, &hook_types);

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
        let col = self
            .archetypes
            .get_mut(meta.archetype_id)
            .get_column_mut(type_id)?;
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
        if !self.is_alive(entity) {
            return Err("entity is dead");
        }

        let meta = self.entities[entity.index() as usize];
        let archetype_id = meta.archetype_id;
        let row = meta.row as usize;

        if !self.archetypes.get(archetype_id).has_component(type_id) {
            return Ok(false);
        }

        // Check removal guards.
        let cascade_ids = self.check_removal_guards(entity, type_id)?;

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
                let target = self
                    .archetypes
                    .get_or_insert(&refs, self.change_detection.consumer_count());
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

        self.move_entity_to_archetype(entity, archetype_id, row as u32, target_id, &[]);

        // Fire on_remove hook.
        self.fire_on_remove_hooks(entity, &[type_id]);

        // Cascade: remove dependent components.
        for dep_tid in cascade_ids {
            self.remove_component_by_id(entity, dep_tid).ok();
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
        for table in self.archetypes.tables_iter_mut() {
            let entities: Vec<Entity> = table.entities().to_vec();
            if let Some(col) = table.get_column_mut(type_id) {
                for (row, &entity) in entities.iter().enumerate() {
                    result.push((entity, col.get_mut(row)));
                }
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

    /// Clear all per-component dirty and added bits for ALL consumers across
    /// every archetype. Used by the legacy per-phase clearing path and tests.
    pub fn clear_change_bits(&mut self) {
        for table in self.archetypes.tables_iter() {
            table.clear_all_change_bits();
        }
    }

    /// Clear dirty and added bits for a specific consumer across all archetypes.
    /// Called by the executor after each system completes.
    pub fn clear_change_bits_for_consumer(&self, consumer: ConsumerId) {
        for table in self.archetypes.tables_iter() {
            table.clear_change_bits_for_consumer(consumer);
        }
    }

    pub(crate) unsafe fn clear_change_bits_for_consumer_raw(
        world: *const World,
        consumer: ConsumerId,
    ) {
        let archetypes = unsafe { &*Self::archetypes_raw(world) };
        for table in archetypes.tables_iter() {
            table.clear_change_bits_for_consumer(consumer);
        }
    }

    /// Register a change-detection consumer and return its id.
    /// Also grows all existing archetype tables to have bitsets for the new consumer.
    pub fn register_consumer(&mut self, name: &'static str) -> ConsumerId {
        let id = self.change_detection.register_consumer(name);
        let count = self.change_detection.consumer_count();
        self.archetypes.grow_consumers(count);
        id
    }

    /// Return the current consumer count from the change detection registry.
    pub fn consumer_count(&self) -> u32 {
        self.change_detection.consumer_count()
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
    ) {
        // Collect the target archetype's component types.
        let target_types: Vec<ComponentTypeId> = self
            .archetypes
            .get(new_archetype_id)
            .component_types()
            .to_vec();

        // Buffer component data: for each component in the target archetype,
        // copy the raw bytes into a temporary Vec<u8>.
        let mut buffered: Vec<(ComponentTypeId, Vec<u8>)> = Vec::with_capacity(target_types.len());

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
                buffered.push((tid, buf));
                continue;
            }

            // Copy from old archetype column.
            if old_row == u32::MAX {
                panic!(
                    "reserved entity move is missing component data for {:?}",
                    tid
                );
            }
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
            buffered.push((tid, buf));
        }

        // Use swap_remove_row_forget: the bytes have already been copied to
        // `buffered` (or were dropped by the caller in the skip case), so we
        // must not run drop_fn again.
        if old_row != u32::MAX {
            let swapped = self
                .archetypes
                .get_mut(old_archetype_id)
                .swap_remove_row_forget(old_row as usize);
            if let Some(moved_entity) = swapped {
                self.entities[moved_entity.index() as usize].row = old_row;
            }
        }

        // Push to new archetype.
        let component_data: Vec<(ComponentTypeId, *const u8)> = buffered
            .iter()
            .map(|(tid, buf)| (*tid, buf.as_ptr()))
            .collect();
        let new_row = unsafe {
            // SAFETY: each pointer in component_data points to a valid
            // buffer of the correct size for the corresponding column.
            self.archetypes
                .get_mut(new_archetype_id)
                .push_row(entity, &component_data)
        };

        // Update entity metadata.
        let meta = &mut self.entities[entity.index() as usize];
        meta.archetype_id = new_archetype_id;
        meta.row = new_row as u32;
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

        let mut visited: HashSet<ComponentTypeId> = current_types.iter().copied().collect();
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
    ) -> ArchetypeId {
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
        let target = self
            .archetypes
            .get_or_insert(&refs, self.change_detection.consumer_count());

        // Cache add edge for the primary component (first in new_type_ids).
        if let Some(&primary) = new_type_ids.first() {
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

    /// Clone a single entity without its children. Copies all component data
    /// except `Parent` and `Children`.
    pub(crate) fn clone_single_entity(&mut self, source: Entity) -> Entity {
        use crate::hierarchy::{Children, Parent};

        let cloned = self.spawn();

        let parent_type_id = ComponentTypeId::of::<Parent>();
        let children_type_id = ComponentTypeId::of::<Children>();

        // Get the archetype's component types for the source entity.
        let meta = self.entities[source.index() as usize];
        let component_types: Vec<ComponentTypeId> = self
            .archetypes
            .get(meta.archetype_id)
            .component_types()
            .to_vec();

        for type_id in component_types {
            // Skip hierarchy components — they'll be rebuilt.
            if type_id == parent_type_id || type_id == children_type_id {
                continue;
            }

            let info = match self.component_registry.get(type_id) {
                Some(i) => i,
                None => continue,
            };
            let size = info.layout.size();
            let clone_fn = info.clone_fn;
            let drop_fn = info.drop_fn;

            // Read source bytes into a temporary buffer, cloning if possible.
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

            unsafe {
                let _ = self.add_component_by_id(cloned, type_id, buf.as_ptr(), size);
            }

            // If clone_fn was used, we need to drop the temp buf's contents
            // since add_component_by_id did a memcpy (the buf owns a clone).
            if let (Some(df), true) = (drop_fn, clone_fn.is_some()) {
                unsafe { df(buf.as_mut_ptr()) };
            }
        }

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
    /// event queues. The script host holds GC handles that are not
    /// meaningfully cloneable from Rust, so it is also fresh.
    pub fn snapshot(&self) -> Self {
        Self {
            entities: self.entities.clone(),
            free_list: self.free_list.clone(),
            alive_count: self.alive_count,
            entity_ids: self.entity_ids.clone(),
            id_to_entity: self.id_to_entity.clone(),
            archetypes: self.archetypes.clone_deep(),
            component_registry: self.component_registry.clone(),
            script_host: ScriptHost::new(),
            resources: Resources::new(),
            events: Events::new(),
            on_add_hooks: HashMap::new(),
            on_remove_hooks: HashMap::new(),
            hook_depth: 0,
            change_detection: ChangeDetection::new(),
            delayed_destroys: Vec::new(),
            multi_instance_map: self.multi_instance_map.clone_deep(),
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
mod tests {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Position {
        x: f32,
        y: f32,
        z: f32,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Velocity {
        x: f32,
        y: f32,
        z: f32,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Health {
        hp: u32,
    }

    fn world_with_components() -> World {
        let mut world = World::new();
        world.register_component::<Position>("Position");
        world.register_component::<Velocity>("Velocity");
        world.register_component::<Health>("Health");
        world
    }

    #[test]
    fn spawn_returns_valid_entity() {
        let mut world = World::new();
        let e = world.spawn();
        assert_eq!(e.generation(), 1);
        assert_eq!(e.index(), 0);
    }

    #[test]
    fn multiple_spawns_unique() {
        let mut world = World::new();
        let e0 = world.spawn();
        let e1 = world.spawn();
        let e2 = world.spawn();
        assert_ne!(e0.index(), e1.index());
        assert_ne!(e1.index(), e2.index());
        assert_ne!(e0.index(), e2.index());
    }

    #[test]
    fn is_alive_true_for_live() {
        let mut world = World::new();
        let e = world.spawn();
        assert!(world.is_alive(e));
    }

    #[test]
    fn is_alive_false_after_despawn() {
        let mut world = World::new();
        let e = world.spawn();
        world.despawn(e);
        assert!(!world.is_alive(e));
    }

    #[test]
    fn despawn_recycles_index() {
        let mut world = World::new();
        let e1 = world.spawn();
        let idx = e1.index();
        world.despawn(e1);
        let e2 = world.spawn();
        assert_eq!(e2.index(), idx);
        assert_eq!(e2.generation(), 2);
    }

    #[test]
    fn stale_handle_fails() {
        let mut world = World::new();
        let e1 = world.spawn();
        world.despawn(e1);
        let e2 = world.spawn();

        assert!(!world.is_alive(e1), "old handle must be stale");
        assert!(world.is_alive(e2), "recycled entity must be alive");
        assert_eq!(e1.index(), e2.index());
        assert_ne!(e1.generation(), e2.generation());
    }

    #[test]
    fn freelist_lifo() {
        let mut world = World::new();
        let e0 = world.spawn();
        let e1 = world.spawn();
        let e2 = world.spawn();

        world.despawn(e0);
        world.despawn(e1);
        world.despawn(e2);

        // LIFO: e2 was pushed last, popped first.
        let r0 = world.spawn();
        let r1 = world.spawn();
        let r2 = world.spawn();

        assert_eq!(r0.index(), e2.index());
        assert_eq!(r1.index(), e1.index());
        assert_eq!(r2.index(), e0.index());
    }

    #[test]
    fn entity_id_assignment() {
        let mut world = World::new();
        let e = world.spawn();
        let id = world.assign_id(e);
        assert_eq!(world.lookup_by_id(id), Some(e));
        assert_eq!(world.get_entity_id(e), Some(id));
    }

    #[test]
    fn entity_id_removed_on_despawn() {
        let mut world = World::new();
        let e = world.spawn();
        let id = world.assign_id(e);
        world.despawn(e);
        assert_eq!(world.lookup_by_id(id), None);
    }

    #[test]
    fn add_and_get_component() {
        let mut world = world_with_components();
        let e = world.spawn();
        let pos = Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        world.add_component(e, pos);
        assert_eq!(world.get_component::<Position>(e), Some(&pos));
    }

    #[test]
    fn add_component_moves_archetype() {
        let mut world = world_with_components();
        let e = world.spawn();
        world.add_component(
            e,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.add_component(
            e,
            Velocity {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
        );

        let meta = world.entities[e.index() as usize];
        let table = world.archetypes.get(meta.archetype_id);
        let pos_tid = ComponentTypeId::of::<Position>();
        let vel_tid = ComponentTypeId::of::<Velocity>();
        assert!(table.has_component(pos_tid));
        assert!(table.has_component(vel_tid));
    }

    #[test]
    fn remove_component_moves_archetype() {
        let mut world = world_with_components();
        let e = world.spawn();
        world.add_component(
            e,
            Position {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
        );
        world.add_component(
            e,
            Velocity {
                x: 4.0,
                y: 5.0,
                z: 6.0,
            },
        );

        let removed = world.remove_component::<Position>(e);
        assert!(removed);
        assert!(world.get_component::<Position>(e).is_none());
        assert_eq!(
            world.get_component::<Velocity>(e),
            Some(&Velocity {
                x: 4.0,
                y: 5.0,
                z: 6.0
            })
        );
    }

    #[test]
    fn get_component_mut_modifies() {
        let mut world = world_with_components();
        let e = world.spawn();
        world.add_component(e, Health { hp: 100 });

        if let Some(h) = world.get_component_mut::<Health>(e) {
            h.hp = 50;
        }

        assert_eq!(world.get_component::<Health>(e), Some(&Health { hp: 50 }));
    }

    #[test]
    fn multiple_entities_same_archetype() {
        let mut world = world_with_components();
        let e0 = world.spawn();
        let e1 = world.spawn();
        let e2 = world.spawn();

        world.add_component(
            e0,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.add_component(
            e1,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.add_component(
            e2,
            Position {
                x: 3.0,
                y: 0.0,
                z: 0.0,
            },
        );

        assert_eq!(
            world.get_component::<Position>(e0),
            Some(&Position {
                x: 1.0,
                y: 0.0,
                z: 0.0
            })
        );
        assert_eq!(
            world.get_component::<Position>(e1),
            Some(&Position {
                x: 2.0,
                y: 0.0,
                z: 0.0
            })
        );
        assert_eq!(
            world.get_component::<Position>(e2),
            Some(&Position {
                x: 3.0,
                y: 0.0,
                z: 0.0
            })
        );
    }

    #[test]
    fn despawn_cleans_components() {
        let mut world = world_with_components();
        let e0 = world.spawn();
        let e1 = world.spawn();

        world.add_component(
            e0,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.add_component(
            e1,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );

        // Both are in the same archetype.
        let meta0 = world.entities[e0.index() as usize];
        let archetype_id = meta0.archetype_id;
        assert_eq!(world.archetypes.get(archetype_id).len(), 2);

        world.despawn(e0);
        assert_eq!(world.archetypes.get(archetype_id).len(), 1);
    }

    #[test]
    fn overwrite_existing_component() {
        let mut world = world_with_components();
        let e = world.spawn();
        world.add_component(e, Health { hp: 100 });
        world.add_component(e, Health { hp: 42 });
        assert_eq!(world.get_component::<Health>(e), Some(&Health { hp: 42 }));
    }

    #[test]
    fn despawn_reserved_entity_before_flush() {
        let mut world = World::new();
        let e = world.reserve_entity();
        assert!(world.is_alive(e));
        assert!(world.despawn(e));
        assert!(!world.is_alive(e));
    }

    #[test]
    fn reserve_then_flush_then_despawn() {
        let mut world = World::new();
        let e = world.reserve_entity();
        world.flush_reserved_entity(e);
        assert!(world.is_alive(e));
        assert!(world.despawn(e));
        assert!(!world.is_alive(e));
    }

    #[test]
    fn forged_entity_with_freed_generation_is_not_alive() {
        let mut world = World::new();
        let e = world.spawn();
        let index = e.index();
        assert!(world.despawn(e));

        let freed_generation = world.entities[index as usize].generation;
        let forged = Entity::new(index, freed_generation);
        assert!(
            !world.is_alive(forged),
            "despawned slots must stay dead until spawn marks them alive again"
        );
    }

    #[test]
    fn reserved_entity_can_receive_component_before_flush() {
        let mut world = world_with_components();
        let e = world.reserve_entity();
        world.add_component(e, Health { hp: 7 });

        assert!(world.is_alive(e));
        assert_eq!(world.get_component::<Health>(e), Some(&Health { hp: 7 }));

        world.flush_reserved_entity(e);
        assert_eq!(world.get_component::<Health>(e), Some(&Health { hp: 7 }));
    }

    #[test]
    fn flush_reserved_entity_double_call_is_noop() {
        let mut world = World::new();
        let e = world.reserve_entity();
        world.flush_reserved_entity(e);
        world.flush_reserved_entity(e);
        assert!(world.is_alive(e));
        assert_eq!(world.alive_count(), 1);
    }

    #[test]
    fn assign_specific_id_and_lookup() {
        let mut world = World::new();
        let e = world.spawn();
        let id = Uuid::parse_str("12345678-1234-1234-1234-123456789abc").unwrap();
        world.assign_specific_id(e, id);
        assert_eq!(world.get_entity_id(e), Some(id));
        assert_eq!(world.lookup_by_id(id), Some(e));
    }

    #[test]
    #[should_panic(expected = "UUID already in use")]
    fn assign_specific_id_duplicate_panics() {
        let mut world = World::new();
        let e1 = world.spawn();
        let e2 = world.spawn();
        let id = Uuid::parse_str("12345678-1234-1234-1234-123456789abc").unwrap();
        world.assign_specific_id(e1, id);
        world.assign_specific_id(e2, id);
    }

    #[test]
    #[should_panic(expected = "entity is not alive")]
    fn assign_specific_id_dead_entity_panics() {
        let mut world = World::new();
        let e = world.spawn();
        world.despawn(e);
        let id = Uuid::parse_str("12345678-1234-1234-1234-123456789abc").unwrap();
        world.assign_specific_id(e, id);
    }

    #[test]
    fn test_add_component_by_id_success() {
        let mut world = world_with_components();
        let e = world.spawn();
        let pos = Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let type_id = ComponentTypeId::of::<Position>();
        let result = unsafe {
            world.add_component_by_id(
                e,
                type_id,
                &pos as *const Position as *const u8,
                std::mem::size_of::<Position>(),
            )
        };
        assert!(result.is_ok());
        assert_eq!(world.get_component::<Position>(e), Some(&pos));
    }

    #[test]
    fn test_add_component_by_id_overwrite() {
        let mut world = world_with_components();
        let e = world.spawn();
        let type_id = ComponentTypeId::of::<Position>();
        let first = Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let second = Position {
            x: 9.0,
            y: 8.0,
            z: 7.0,
        };
        unsafe {
            world
                .add_component_by_id(
                    e,
                    type_id,
                    &first as *const Position as *const u8,
                    std::mem::size_of::<Position>(),
                )
                .unwrap();
            world
                .add_component_by_id(
                    e,
                    type_id,
                    &second as *const Position as *const u8,
                    std::mem::size_of::<Position>(),
                )
                .unwrap();
        }
        assert_eq!(world.get_component::<Position>(e), Some(&second));
    }

    #[test]
    fn test_add_component_by_id_dead_entity() {
        let mut world = world_with_components();
        let e = world.spawn();
        world.despawn(e);
        let type_id = ComponentTypeId::of::<Position>();
        let pos = Position {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let result = unsafe {
            world.add_component_by_id(
                e,
                type_id,
                &pos as *const Position as *const u8,
                std::mem::size_of::<Position>(),
            )
        };
        assert!(result.is_err());
    }

    #[test]
    fn test_add_component_by_id_unregistered_type() {
        let mut world = World::new();
        let e = world.spawn();
        let type_id = ComponentTypeId::of::<Position>();
        let pos = Position {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let result = unsafe {
            world.add_component_by_id(
                e,
                type_id,
                &pos as *const Position as *const u8,
                std::mem::size_of::<Position>(),
            )
        };
        assert!(result.is_err());
    }

    #[test]
    fn test_add_component_by_id_wrong_size() {
        let mut world = world_with_components();
        let e = world.spawn();
        let type_id = ComponentTypeId::of::<Position>();
        let buf = [0u8; 1];
        let result = unsafe { world.add_component_by_id(e, type_id, buf.as_ptr(), buf.len()) };
        assert!(result.is_err());
    }

    #[test]
    fn test_remove_component_by_id_success() {
        let mut world = world_with_components();
        let e = world.spawn();
        let type_id = ComponentTypeId::of::<Position>();
        let pos = Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        unsafe {
            world
                .add_component_by_id(
                    e,
                    type_id,
                    &pos as *const Position as *const u8,
                    std::mem::size_of::<Position>(),
                )
                .unwrap();
        }
        let result = world.remove_component_by_id(e, type_id);
        assert_eq!(result, Ok(true));
        assert!(world.get_component::<Position>(e).is_none());
    }

    #[test]
    fn test_remove_component_by_id_not_present() {
        let mut world = world_with_components();
        let e = world.spawn();
        let type_id = ComponentTypeId::of::<Position>();
        let result = world.remove_component_by_id(e, type_id);
        assert_eq!(result, Ok(false));
    }

    #[test]
    fn test_remove_component_by_id_dead_entity() {
        let mut world = world_with_components();
        let e = world.spawn();
        world.despawn(e);
        let type_id = ComponentTypeId::of::<Position>();
        let result = world.remove_component_by_id(e, type_id);
        assert!(result.is_err());
    }

    #[test]
    fn iter_component_by_id_finds_all_entities() {
        let mut world = world_with_components();
        let e1 = world.spawn();
        let e2 = world.spawn();
        let e3 = world.spawn();

        world.add_component(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.add_component(
            e2,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.add_component(
            e3,
            Velocity {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let type_id = ComponentTypeId::of::<Position>();
        let results: Vec<(Entity, *const u8)> = world.iter_component_by_id(type_id).collect();

        assert_eq!(results.len(), 2);
        let entities: Vec<Entity> = results.iter().map(|(e, _)| *e).collect();
        assert!(entities.contains(&e1));
        assert!(entities.contains(&e2));
        assert!(!entities.contains(&e3));
    }

    #[test]
    fn iter_component_by_id_reads_correct_data() {
        let mut world = world_with_components();
        let e = world.spawn();
        let pos = Position {
            x: 3.0,
            y: 4.0,
            z: 5.0,
        };
        world.add_component(e, pos);

        let type_id = ComponentTypeId::of::<Position>();
        let results: Vec<_> = world.iter_component_by_id(type_id).collect();

        assert_eq!(results.len(), 1);
        let read_pos = unsafe { &*(results[0].1 as *const Position) };
        assert_eq!(*read_pos, pos);
    }

    #[test]
    fn iter_component_by_id_empty_for_missing_type() {
        let mut world = world_with_components();
        let e = world.spawn();
        world.add_component(
            e,
            Position {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let type_id = ComponentTypeId::of::<Health>();
        let results: Vec<_> = world.iter_component_by_id(type_id).collect();
        assert!(results.is_empty());
    }

    #[test]
    fn iter_component_by_id_mut_modifies_data() {
        let mut world = world_with_components();
        let e = world.spawn();
        world.add_component(e, Health { hp: 100 });

        let type_id = ComponentTypeId::of::<Health>();
        let results = world.iter_component_by_id_mut(type_id);
        assert_eq!(results.len(), 1);

        unsafe {
            let hp_ptr = results[0].1 as *mut Health;
            (*hp_ptr).hp = 42;
        }

        let health = world.get_component::<Health>(e).unwrap();
        assert_eq!(health.hp, 42);
    }

    #[test]
    fn iter_component_by_id_across_archetypes() {
        let mut world = world_with_components();
        let e1 = world.spawn();
        let e2 = world.spawn();

        world.add_component(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.add_component(
            e2,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.add_component(
            e2,
            Velocity {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let type_id = ComponentTypeId::of::<Position>();
        let results: Vec<_> = world.iter_component_by_id(type_id).collect();

        assert_eq!(results.len(), 2);
        let entities: Vec<Entity> = results.iter().map(|(e, _)| *e).collect();
        assert!(entities.contains(&e1));
        assert!(entities.contains(&e2));
    }

    #[test]
    fn iter_component_by_id_dynamic_registration() {
        use crate::script_host::{CallbackMask, GCHandle};
        use crate::script_slot::ScriptSlot;
        use std::alloc::Layout;

        let mut world = World::new();
        let comp_id = ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            comp_id,
            Layout::new::<ScriptSlot>(),
            None,
            None,
            "TestScript",
        );

        let e = world.spawn();
        let entity_bits = (e.generation() as u64) << 32 | e.index() as u64;
        let slot = ScriptSlot::new(GCHandle(42), entity_bits, CallbackMask::ALL);
        unsafe {
            world
                .add_component_by_id(
                    e,
                    comp_id,
                    &slot as *const ScriptSlot as *const u8,
                    std::mem::size_of::<ScriptSlot>(),
                )
                .unwrap();
        }

        let results: Vec<_> = world.iter_component_by_id(comp_id).collect();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0, e);

        let read_slot = unsafe { &*(results[0].1 as *const ScriptSlot) };
        assert_eq!(read_slot.gc_handle, 42);
        assert!(read_slot.is_enabled());
    }

    #[test]
    fn all_entities_excludes_despawned() {
        let mut world = World::new();
        let e0 = world.spawn();
        let e1 = world.spawn();
        let e2 = world.spawn();

        world.despawn(e1);

        let alive: Vec<Entity> = world.all_entities().collect();
        assert_eq!(alive.len(), 2);
        assert!(alive.contains(&e0));
        assert!(!alive.contains(&e1));
        assert!(alive.contains(&e2));
    }

    #[test]
    fn all_entities_includes_recycled() {
        let mut world = World::new();
        let e0 = world.spawn();
        let e1 = world.spawn();

        world.despawn(e0);
        assert_eq!(world.all_entities().count(), 1);

        // Recycling the despawned slot should make the new entity appear alive.
        let e2 = world.spawn();
        assert_eq!(e2.index(), e0.index());
        assert_ne!(e2.generation(), e0.generation());

        let alive: Vec<Entity> = world.all_entities().collect();
        assert_eq!(alive.len(), 2);
        assert!(alive.contains(&e1));
        assert!(alive.contains(&e2));
        assert!(!alive.contains(&e0));
    }

    // -----------------------------------------------------------------------
    // Component compatibility system tests
    // -----------------------------------------------------------------------

    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Transform3D {
        x: f32,
        y: f32,
        z: f32,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Camera {
        fov: f32,
    }

    impl Default for Camera {
        fn default() -> Self {
            Self { fov: 60.0 }
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    #[allow(dead_code)]
    struct Light {
        intensity: f32,
    }

    /// Component A that requires B (for transitive / cycle tests).
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct CompA;

    /// Component B that requires C (for transitive tests) or A (for cycle tests).
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct CompB;

    /// Component C (leaf requirement).
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct CompC;

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct SharedRequired {
        value: i32,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct RequiresSharedA;

    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct RequiresSharedB;

    fn shared_required_default(value: i32) -> DefaultFn {
        Arc::new(move |buf| {
            let val = SharedRequired { value };
            let size = std::mem::size_of::<SharedRequired>();
            unsafe {
                let src = &val as *const SharedRequired as *const u8;
                buf.extend_from_slice(std::slice::from_raw_parts(src, size));
            }
        })
    }

    /// Set up a world where Camera requires Transform3D with Prevent policy.
    fn world_with_camera_requires_transform() -> World {
        let mut world = World::new();
        world.register_component::<Transform3D>("Transform3D");
        world.register_component::<Camera>("Camera");
        {
            let camera_tid = ComponentTypeId::of::<Camera>();
            let info = world.component_registry_mut().get_mut(camera_tid).unwrap();
            info.add_required::<Transform3D>("Transform3D", RemovalPolicy::Prevent);
        }
        world.component_registry_mut().rebuild_required_by();
        world
    }

    #[test]
    fn resolve_requirements_direct() {
        let mut world = world_with_camera_requires_transform();
        let e = world.spawn();

        world.add_component(e, Camera { fov: 90.0 });

        assert_eq!(
            world.get_component::<Camera>(e),
            Some(&Camera { fov: 90.0 })
        );
        assert_eq!(
            world.get_component::<Transform3D>(e),
            Some(&Transform3D::default())
        );
    }

    #[test]
    fn resolve_requirements_transitive() {
        let mut world = World::new();
        world.register_component::<CompA>("CompA");
        world.register_component::<CompB>("CompB");
        world.register_component::<CompC>("CompC");
        {
            let a_tid = ComponentTypeId::of::<CompA>();
            let info = world.component_registry_mut().get_mut(a_tid).unwrap();
            info.add_required::<CompB>("CompB", RemovalPolicy::Prevent);
        }
        {
            let b_tid = ComponentTypeId::of::<CompB>();
            let info = world.component_registry_mut().get_mut(b_tid).unwrap();
            info.add_required::<CompC>("CompC", RemovalPolicy::Prevent);
        }
        world.component_registry_mut().rebuild_required_by();

        let e = world.spawn();
        world.add_component(e, CompA);

        assert!(world.get_component::<CompA>(e).is_some());
        assert!(world.get_component::<CompB>(e).is_some());
        assert!(world.get_component::<CompC>(e).is_some());
    }

    #[test]
    fn resolve_requirements_already_present() {
        let mut world = world_with_camera_requires_transform();
        let e = world.spawn();

        // Add Transform3D first with specific values.
        let custom_t = Transform3D {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        world.add_component(e, custom_t);

        // Now add Camera: Transform3D should NOT be overwritten.
        world.add_component(e, Camera { fov: 90.0 });

        assert_eq!(world.get_component::<Transform3D>(e), Some(&custom_t));
        assert_eq!(
            world.get_component::<Camera>(e),
            Some(&Camera { fov: 90.0 })
        );
    }

    #[test]
    fn resolve_requirements_cycle() {
        let mut world = World::new();
        world.register_component::<CompA>("CompA");
        world.register_component::<CompB>("CompB");
        {
            let a_tid = ComponentTypeId::of::<CompA>();
            let info = world.component_registry_mut().get_mut(a_tid).unwrap();
            info.add_required::<CompB>("CompB", RemovalPolicy::Prevent);
        }
        {
            let b_tid = ComponentTypeId::of::<CompB>();
            let info = world.component_registry_mut().get_mut(b_tid).unwrap();
            info.add_required::<CompA>("CompA", RemovalPolicy::Prevent);
        }
        world.component_registry_mut().rebuild_required_by();

        let e = world.spawn();
        // This must not infinite-loop.
        world.add_component(e, CompA);

        assert!(world.get_component::<CompA>(e).is_some());
        assert!(world.get_component::<CompB>(e).is_some());
    }

    #[test]
    fn required_defaults_use_the_direct_requirement_edge() {
        let mut world = World::new();
        world.register_component::<SharedRequired>("SharedRequired");
        world.register_component::<RequiresSharedA>("RequiresSharedA");
        world.register_component::<RequiresSharedB>("RequiresSharedB");
        let shared_id = ComponentTypeId::of::<SharedRequired>();
        {
            let a_tid = ComponentTypeId::of::<RequiresSharedA>();
            let info = world.component_registry_mut().get_mut(a_tid).unwrap();
            info.add_required_by_id(
                shared_id,
                "SharedRequired",
                Some(shared_required_default(11)),
                RemovalPolicy::Prevent,
            );
        }
        {
            let b_tid = ComponentTypeId::of::<RequiresSharedB>();
            let info = world.component_registry_mut().get_mut(b_tid).unwrap();
            info.add_required_by_id(
                shared_id,
                "SharedRequired",
                Some(shared_required_default(22)),
                RemovalPolicy::Prevent,
            );
        }
        world.component_registry_mut().rebuild_required_by();

        let a_entity = world.spawn();
        world.add_component(a_entity, RequiresSharedA);
        assert_eq!(
            world.get_component::<SharedRequired>(a_entity),
            Some(&SharedRequired { value: 11 })
        );

        let b_entity = world.spawn();
        world.add_component(b_entity, RequiresSharedB);
        assert_eq!(
            world.get_component::<SharedRequired>(b_entity),
            Some(&SharedRequired { value: 22 })
        );
    }

    #[test]
    fn single_transition_with_requirements() {
        let mut world = world_with_camera_requires_transform();
        let e = world.spawn();

        // Track the archetype before adding.
        let arch_before = world.entities[e.index() as usize].archetype_id;

        world.add_component(e, Camera { fov: 90.0 });

        let arch_after = world.entities[e.index() as usize].archetype_id;

        // The entity should now have exactly Camera and Transform3D.
        assert!(world.get_component::<Camera>(e).is_some());
        assert!(world.get_component::<Transform3D>(e).is_some());

        // Only ONE archetype transition: from empty to {Camera, Transform3D}.
        assert_ne!(arch_before, arch_after);

        let table = world.archetypes.get(arch_after);
        assert_eq!(table.component_types().len(), 2);
    }

    #[test]
    fn removal_guard_prevent() {
        let mut world = world_with_camera_requires_transform();
        let e = world.spawn();
        world.add_component(e, Camera { fov: 90.0 });

        // Transform3D is required by Camera with Prevent policy: removal should fail.
        let removed = world.remove_component::<Transform3D>(e);
        assert!(!removed);

        // Both components should still be present.
        assert!(world.get_component::<Transform3D>(e).is_some());
        assert!(world.get_component::<Camera>(e).is_some());
    }

    #[test]
    fn removal_guard_cascade() {
        let mut world = World::new();
        world.register_component::<Transform3D>("Transform3D");
        world.register_component::<Camera>("Camera");
        {
            let camera_tid = ComponentTypeId::of::<Camera>();
            let info = world.component_registry_mut().get_mut(camera_tid).unwrap();
            info.add_required::<Transform3D>("Transform3D", RemovalPolicy::Cascade);
        }
        world.component_registry_mut().rebuild_required_by();

        let e = world.spawn();
        world.add_component(e, Camera { fov: 90.0 });

        assert!(world.get_component::<Camera>(e).is_some());
        assert!(world.get_component::<Transform3D>(e).is_some());

        // Removing Transform3D should cascade-remove Camera.
        let removed = world.remove_component::<Transform3D>(e);
        assert!(removed);

        assert!(world.get_component::<Transform3D>(e).is_none());
        assert!(world.get_component::<Camera>(e).is_none());
    }

    #[test]
    fn removal_guard_warn() {
        let mut world = World::new();
        world.register_component::<Transform3D>("Transform3D");
        world.register_component::<Camera>("Camera");
        {
            let camera_tid = ComponentTypeId::of::<Camera>();
            let info = world.component_registry_mut().get_mut(camera_tid).unwrap();
            info.add_required::<Transform3D>("Transform3D", RemovalPolicy::Warn);
        }
        world.component_registry_mut().rebuild_required_by();

        let e = world.spawn();
        world.add_component(e, Camera { fov: 90.0 });

        // Removing Transform3D with Warn policy should succeed (just logs).
        let removed = world.remove_component::<Transform3D>(e);
        assert!(removed);

        assert!(world.get_component::<Transform3D>(e).is_none());
        // Camera remains.
        assert!(world.get_component::<Camera>(e).is_some());
    }

    #[test]
    fn add_component_by_id_resolves_requirements() {
        let mut world = world_with_camera_requires_transform();
        let e = world.spawn();
        let camera = Camera { fov: 75.0 };
        let camera_tid = ComponentTypeId::of::<Camera>();

        let result = unsafe {
            world.add_component_by_id(
                e,
                camera_tid,
                &camera as *const Camera as *const u8,
                std::mem::size_of::<Camera>(),
            )
        };
        assert!(result.is_ok());

        assert_eq!(
            world.get_component::<Camera>(e),
            Some(&Camera { fov: 75.0 })
        );
        assert_eq!(
            world.get_component::<Transform3D>(e),
            Some(&Transform3D::default())
        );
    }

    #[test]
    fn hooks_fire_on_add() {
        use std::sync::atomic::{AtomicU32, Ordering};

        let mut world = world_with_components();
        let counter = Arc::new(AtomicU32::new(0));
        let counter_clone = counter.clone();

        let pos_tid = ComponentTypeId::of::<Position>();
        world.on_add(
            pos_tid,
            ComponentHook {
                label: "test_add",
                callback: Arc::new(move |_world, _entity| {
                    counter_clone.fetch_add(1, Ordering::SeqCst);
                }),
            },
        );

        let e = world.spawn();
        world.add_component(
            e,
            Position {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
        );

        assert_eq!(counter.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn hooks_fire_on_remove() {
        use std::sync::atomic::{AtomicU32, Ordering};

        let mut world = world_with_components();
        let counter = Arc::new(AtomicU32::new(0));
        let counter_clone = counter.clone();

        let pos_tid = ComponentTypeId::of::<Position>();
        world.on_remove(
            pos_tid,
            ComponentHook {
                label: "test_remove",
                callback: Arc::new(move |_world, _entity| {
                    counter_clone.fetch_add(1, Ordering::SeqCst);
                }),
            },
        );

        let e = world.spawn();
        world.add_component(
            e,
            Position {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
        );

        let removed = world.remove_component::<Position>(e);
        assert!(removed);

        assert_eq!(counter.load(Ordering::SeqCst), 1);
    }

    /// Helper types for the hook depth test. We need enough distinct component
    /// types to chain 9+ hooks before any overwrite short-circuit stops the
    /// recursion.
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Depth0;
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Depth1;
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Depth2;
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Depth3;
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Depth4;
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Depth5;
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Depth6;
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Depth7;
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Depth8;
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    struct Depth9;

    #[test]
    #[should_panic(expected = "component hook recursion limit exceeded")]
    fn hook_depth_guard() {
        let mut world = World::new();
        world.register_component::<Depth0>("Depth0");
        world.register_component::<Depth1>("Depth1");
        world.register_component::<Depth2>("Depth2");
        world.register_component::<Depth3>("Depth3");
        world.register_component::<Depth4>("Depth4");
        world.register_component::<Depth5>("Depth5");
        world.register_component::<Depth6>("Depth6");
        world.register_component::<Depth7>("Depth7");
        world.register_component::<Depth8>("Depth8");
        world.register_component::<Depth9>("Depth9");

        // Chain: adding Depth0 -> hook adds Depth1 -> hook adds Depth2 -> ...
        // This chain is 10 levels deep, exceeding the limit of 8.
        let d1 = ComponentTypeId::of::<Depth0>();
        let d2 = ComponentTypeId::of::<Depth1>();
        let d3 = ComponentTypeId::of::<Depth2>();
        let d4 = ComponentTypeId::of::<Depth3>();
        let d5 = ComponentTypeId::of::<Depth4>();
        let d6 = ComponentTypeId::of::<Depth5>();
        let d7 = ComponentTypeId::of::<Depth6>();
        let d8 = ComponentTypeId::of::<Depth7>();
        let d9 = ComponentTypeId::of::<Depth8>();

        world.on_add(
            d1,
            ComponentHook {
                label: "d0->d1",
                callback: Arc::new(|w, e| {
                    w.add_component(e, Depth1);
                }),
            },
        );
        world.on_add(
            d2,
            ComponentHook {
                label: "d1->d2",
                callback: Arc::new(|w, e| {
                    w.add_component(e, Depth2);
                }),
            },
        );
        world.on_add(
            d3,
            ComponentHook {
                label: "d2->d3",
                callback: Arc::new(|w, e| {
                    w.add_component(e, Depth3);
                }),
            },
        );
        world.on_add(
            d4,
            ComponentHook {
                label: "d3->d4",
                callback: Arc::new(|w, e| {
                    w.add_component(e, Depth4);
                }),
            },
        );
        world.on_add(
            d5,
            ComponentHook {
                label: "d4->d5",
                callback: Arc::new(|w, e| {
                    w.add_component(e, Depth5);
                }),
            },
        );
        world.on_add(
            d6,
            ComponentHook {
                label: "d5->d6",
                callback: Arc::new(|w, e| {
                    w.add_component(e, Depth6);
                }),
            },
        );
        world.on_add(
            d7,
            ComponentHook {
                label: "d6->d7",
                callback: Arc::new(|w, e| {
                    w.add_component(e, Depth7);
                }),
            },
        );
        world.on_add(
            d8,
            ComponentHook {
                label: "d7->d8",
                callback: Arc::new(|w, e| {
                    w.add_component(e, Depth8);
                }),
            },
        );
        world.on_add(
            d9,
            ComponentHook {
                label: "d8->d9",
                callback: Arc::new(|w, e| {
                    w.add_component(e, Depth9);
                }),
            },
        );

        let e = world.spawn();
        world.add_component(e, Depth0);
    }

    // -----------------------------------------------------------------------
    // Entity destruction lifecycle tests
    // -----------------------------------------------------------------------

    #[test]
    fn despawn_fires_on_remove_hooks() {
        use std::sync::atomic::{AtomicU32, Ordering};

        let mut world = world_with_components();
        let pos_tid = ComponentTypeId::of::<Position>();
        let counter = Arc::new(AtomicU32::new(0));

        let counter_clone = counter.clone();
        world.on_remove(
            pos_tid,
            ComponentHook {
                label: "count_remove",
                callback: Arc::new(move |_w, _e| {
                    counter_clone.fetch_add(1, Ordering::SeqCst);
                }),
            },
        );

        let e = world.spawn();
        world.add_component(
            e,
            Position {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
        );

        world.despawn(e);
        assert_eq!(
            counter.load(Ordering::SeqCst),
            1,
            "on_remove hook should fire once during despawn"
        );
    }

    #[test]
    fn despawn_fires_hooks_for_all_components() {
        use std::sync::atomic::{AtomicU32, Ordering};

        let mut world = world_with_components();
        let pos_tid = ComponentTypeId::of::<Position>();
        let vel_tid = ComponentTypeId::of::<Velocity>();

        let pos_count = Arc::new(AtomicU32::new(0));
        let vel_count = Arc::new(AtomicU32::new(0));

        let pc = pos_count.clone();
        world.on_remove(
            pos_tid,
            ComponentHook {
                label: "count_pos",
                callback: Arc::new(move |_w, _e| {
                    pc.fetch_add(1, Ordering::SeqCst);
                }),
            },
        );

        let vc = vel_count.clone();
        world.on_remove(
            vel_tid,
            ComponentHook {
                label: "count_vel",
                callback: Arc::new(move |_w, _e| {
                    vc.fetch_add(1, Ordering::SeqCst);
                }),
            },
        );

        let e = world.spawn();
        world.add_component(
            e,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.add_component(
            e,
            Velocity {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
        );

        world.despawn(e);
        assert_eq!(
            pos_count.load(Ordering::SeqCst),
            1,
            "Position on_remove should fire"
        );
        assert_eq!(
            vel_count.load(Ordering::SeqCst),
            1,
            "Velocity on_remove should fire"
        );
    }

    #[test]
    fn despawn_hooks_fire_after_data_dropped() {
        use std::sync::atomic::{AtomicU32, Ordering};

        let mut world = world_with_components();
        let pos_tid = ComponentTypeId::of::<Position>();

        let hook_fired = Arc::new(AtomicU32::new(0));
        let data_was_none = Arc::new(AtomicU32::new(0));

        let fired_clone = hook_fired.clone();
        let none_clone = data_was_none.clone();
        world.on_remove(
            pos_tid,
            ComponentHook {
                label: "verify_data_gone",
                callback: Arc::new(move |w, e| {
                    fired_clone.fetch_add(1, Ordering::SeqCst);
                    // The hook fires after swap_remove_row, so the entity's
                    // component data should NOT be readable.
                    if w.get_component::<Position>(e).is_none() {
                        none_clone.fetch_add(1, Ordering::SeqCst);
                    }
                }),
            },
        );

        let e = world.spawn();
        world.add_component(
            e,
            Position {
                x: 42.0,
                y: 0.0,
                z: 0.0,
            },
        );

        world.despawn(e);
        assert_eq!(
            hook_fired.load(Ordering::SeqCst),
            1,
            "on_remove hook should fire once during despawn"
        );
        assert_eq!(
            data_was_none.load(Ordering::SeqCst),
            1,
            "component data should not be readable after despawn (per spec)"
        );
    }

    #[test]
    fn despawn_no_hooks_for_empty_archetype() {
        use std::sync::atomic::{AtomicU32, Ordering};

        let mut world = world_with_components();
        let pos_tid = ComponentTypeId::of::<Position>();
        let counter = Arc::new(AtomicU32::new(0));

        let cc = counter.clone();
        world.on_remove(
            pos_tid,
            ComponentHook {
                label: "should_not_fire",
                callback: Arc::new(move |_w, _e| {
                    cc.fetch_add(1, Ordering::SeqCst);
                }),
            },
        );

        // Spawn an entity with no components and despawn it.
        let e = world.spawn();
        world.despawn(e);
        assert_eq!(
            counter.load(Ordering::SeqCst),
            0,
            "no hooks should fire for entities with no components"
        );
    }

    // -- snapshot resource cloning tests --

    #[derive(Debug, Clone, PartialEq)]
    struct GameConfig {
        difficulty: u32,
        name: String,
    }
    impl Resource for GameConfig {}

    // Non-Clone resource to verify snapshot skips it.
    struct GpuDevice {
        _handle: u64,
    }
    impl Resource for GpuDevice {}

    #[test]
    fn snapshot_skips_all_resources() {
        let mut world = world_with_components();
        world.insert_resource(GpuDevice { _handle: 99 });
        world.insert_resource_cloneable(GameConfig {
            difficulty: 3,
            name: "hard".to_string(),
        });

        let snap = world.snapshot();
        // Snapshot should not clone any resources, even cloneable ones.
        assert!(snap.get_resource::<GpuDevice>().is_none());
        assert!(snap.get_resource::<GameConfig>().is_none());
    }

    // ------------------------------------------------------------------
    // Multi-instance component tests
    // ------------------------------------------------------------------

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Collider {
        radius: f32,
    }

    fn world_with_collider() -> World {
        let mut world = World::new();
        world.register_component::<Collider>("Collider");
        world
    }

    #[test]
    fn add_instance_first_uses_base() {
        let mut world = world_with_collider();
        let e = world.spawn();
        let idx = world.add_instance(e, Collider { radius: 1.0 });
        assert_eq!(idx, 0);
        // Should be accessible via normal get_component.
        assert_eq!(
            world.get_component::<Collider>(e),
            Some(&Collider { radius: 1.0 })
        );
    }

    #[test]
    fn add_multiple_instances() {
        let mut world = world_with_collider();
        let e = world.spawn();
        let i0 = world.add_instance(e, Collider { radius: 1.0 });
        let i1 = world.add_instance(e, Collider { radius: 2.0 });
        let i2 = world.add_instance(e, Collider { radius: 3.0 });
        assert_eq!(i0, 0);
        assert_eq!(i1, 1);
        assert_eq!(i2, 2);

        let instances = world.get_instances::<Collider>(e);
        assert_eq!(instances.len(), 3);
        assert_eq!(instances[0], &Collider { radius: 1.0 });
        assert_eq!(instances[1], &Collider { radius: 2.0 });
        assert_eq!(instances[2], &Collider { radius: 3.0 });
    }

    #[test]
    fn get_instances_single_returns_one() {
        let mut world = world_with_collider();
        let e = world.spawn();
        world.add_component(e, Collider { radius: 5.0 });

        let instances = world.get_instances::<Collider>(e);
        assert_eq!(instances.len(), 1);
        assert_eq!(instances[0], &Collider { radius: 5.0 });
    }

    #[test]
    fn get_instances_none_returns_empty() {
        let mut world = world_with_collider();
        let e = world.spawn();
        let instances = world.get_instances::<Collider>(e);
        assert!(instances.is_empty());
    }

    #[test]
    fn remove_extra_instance() {
        let mut world = world_with_collider();
        let e = world.spawn();
        world.add_instance(e, Collider { radius: 1.0 });
        world.add_instance(e, Collider { radius: 2.0 });
        world.add_instance(e, Collider { radius: 3.0 });

        // Remove extra_index 0 (the 2nd overall instance, radius 2.0).
        // Side-table uses swap-remove: radius 3.0 moves to index 0.
        assert!(world.remove_instance::<Collider>(e, 0));

        let instances = world.get_instances::<Collider>(e);
        assert_eq!(instances.len(), 2);
        assert_eq!(instances[0], &Collider { radius: 1.0 }); // base unchanged
        assert_eq!(instances[1], &Collider { radius: 3.0 }); // swapped from end
    }

    #[test]
    fn remove_instance_out_of_range() {
        let mut world = world_with_collider();
        let e = world.spawn();
        world.add_instance(e, Collider { radius: 1.0 });
        assert!(!world.remove_instance::<Collider>(e, 0)); // no extras
        assert!(!world.remove_instance::<Collider>(e, 5)); // out of range
    }

    #[test]
    fn despawn_cleans_multi_instances() {
        let mut world = world_with_collider();
        let e = world.spawn();
        world.add_instance(e, Collider { radius: 1.0 });
        world.add_instance(e, Collider { radius: 2.0 });

        world.despawn(e);

        let base_id = ComponentTypeId::of::<Collider>();
        assert_eq!(world.multi_instance_map().extra_count(e, base_id), 0);
    }

    #[test]
    fn iter_all_instances_across_entities() {
        let mut world = world_with_collider();
        let e1 = world.spawn();
        let e2 = world.spawn();

        world.add_instance(e1, Collider { radius: 1.0 });
        world.add_instance(e1, Collider { radius: 2.0 });
        world.add_instance(e2, Collider { radius: 3.0 });

        let all = world.iter_all_instances::<Collider>();
        assert_eq!(all.len(), 3);

        // Check that all values are present (order may vary).
        let radii: Vec<f32> = all.iter().map(|(_, c)| c.radius).collect();
        assert!(radii.contains(&1.0));
        assert!(radii.contains(&2.0));
        assert!(radii.contains(&3.0));
    }

    #[test]
    fn multi_instance_on_add_hooks_fire() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;

        let mut world = world_with_collider();
        let counter = Arc::new(AtomicU32::new(0));
        let c = counter.clone();
        world.on_add(
            ComponentTypeId::of::<Collider>(),
            ComponentHook {
                label: "count_colliders",
                callback: Arc::new(move |_world, _entity| {
                    c.fetch_add(1, Ordering::Relaxed);
                }),
            },
        );

        let e = world.spawn();
        world.add_instance(e, Collider { radius: 1.0 }); // fires hook (base add)
        world.add_instance(e, Collider { radius: 2.0 }); // fires hook (extra -> base type)

        assert_eq!(counter.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn multi_instance_on_remove_hooks_fire_on_despawn() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;

        let mut world = world_with_collider();
        let counter = Arc::new(AtomicU32::new(0));
        let c = counter.clone();
        world.on_remove(
            ComponentTypeId::of::<Collider>(),
            ComponentHook {
                label: "count_removes",
                callback: Arc::new(move |_world, _entity| {
                    c.fetch_add(1, Ordering::Relaxed);
                }),
            },
        );

        let e = world.spawn();
        world.add_instance(e, Collider { radius: 1.0 });
        world.add_instance(e, Collider { radius: 2.0 });

        world.despawn(e);

        // Should fire: once for extras, once for base archetype removal.
        assert_eq!(counter.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn remove_base_component_cleans_extras() {
        let mut world = world_with_collider();
        let e = world.spawn();
        world.add_instance(e, Collider { radius: 1.0 });
        world.add_instance(e, Collider { radius: 2.0 });
        world.add_instance(e, Collider { radius: 3.0 });

        // Removing the base should also remove all extras.
        world.remove_component::<Collider>(e);

        assert!(world.get_component::<Collider>(e).is_none());
        let base_id = ComponentTypeId::of::<Collider>();
        assert_eq!(world.multi_instance_map().extra_count(e, base_id), 0);
    }

    #[test]
    fn no_archetype_change_for_extras() {
        let mut world = world_with_collider();
        world.register_component::<Position>("Position");
        let e = world.spawn();
        world.add_component(
            e,
            Position {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        );
        world.add_instance(e, Collider { radius: 1.0 });

        let meta_before = world.entity_meta(e);

        // Adding extras should NOT change the archetype.
        world.add_instance(e, Collider { radius: 2.0 });
        world.add_instance(e, Collider { radius: 3.0 });

        let meta_after = world.entity_meta(e);
        assert_eq!(meta_before.archetype_id, meta_after.archetype_id);
    }

    #[test]
    fn multi_instance_on_remove_hooks_fire_on_remove_instance() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;

        let mut world = world_with_collider();
        let counter = Arc::new(AtomicU32::new(0));
        let c = counter.clone();
        world.on_remove(
            ComponentTypeId::of::<Collider>(),
            ComponentHook {
                label: "count_removes",
                callback: Arc::new(move |_world, _entity| {
                    c.fetch_add(1, Ordering::Relaxed);
                }),
            },
        );

        let e = world.spawn();
        world.add_instance(e, Collider { radius: 1.0 });
        world.add_instance(e, Collider { radius: 2.0 });

        world.remove_instance::<Collider>(e, 0);

        assert_eq!(counter.load(Ordering::Relaxed), 1);
    }
}

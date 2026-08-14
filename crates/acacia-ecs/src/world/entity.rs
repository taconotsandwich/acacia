use super::*;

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
            next_index: AtomicU32::new(0),
            entity_ids: HashMap::new(),
            id_to_entity: HashMap::new(),
            archetypes,
            component_registry: ComponentRegistry::new(),
            resources: Resources::new(),
            events: Events::new(),
            on_add_hooks: HashMap::new(),
            on_remove_hooks: HashMap::new(),
            deferred_component_hooks: None,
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
    pub(super) fn bump_structural_epoch(&mut self) {
        self.structural_epoch = self.structural_epoch.saturating_add(1);
    }

    // ------------------------------------------------------------------
    // Entity management
    // ------------------------------------------------------------------

    /// Allocate a new entity. Recycled slots are reused via LIFO free-list.
    pub fn spawn(&mut self) -> Entity {
        self.materialize_reserved();
        let entity = if let Some(index) = self.free_list.pop() {
            let meta = &mut self.entities[index as usize];
            // Generation was already bumped by despawn; reuse it.
            meta.alive = true;
            meta.archetype_id = ArchetypeId::EMPTY;
            meta.row = 0;
            Entity::new(index, meta.generation)
        } else {
            let index = self.next_index.fetch_add(1, Ordering::Relaxed);
            debug_assert_eq!(index, self.entities.len() as u32);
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
                .push_row(ArchetypeId::EMPTY, entity, &[], &[])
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
        self.materialize_reserved();
        let entity = if let Some(index) = self.free_list.pop() {
            let meta = &mut self.entities[index as usize];
            meta.alive = true;
            meta.archetype_id = ArchetypeId::EMPTY;
            meta.row = u32::MAX;
            Entity::new(index, meta.generation)
        } else {
            let index = self.next_index.fetch_add(1, Ordering::Relaxed);
            debug_assert_eq!(index, self.entities.len() as u32);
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

    /// Release an entity that was reserved but never inserted into an archetype.
    ///
    /// This is rollback, not despawn: no component storage exists and despawn
    /// observers must not see an attachment that was never committed.
    #[doc(hidden)]
    pub fn release_reserved_entity(&mut self, entity: Entity) -> bool {
        self.materialize_reserved();
        if !self.is_alive(entity) {
            return false;
        }
        let meta = &mut self.entities[entity.index() as usize];
        if meta.row != u32::MAX {
            return false;
        }
        meta.generation = meta
            .generation
            .checked_add(1)
            .expect("entity generation exhausted");
        meta.alive = false;
        meta.archetype_id = ArchetypeId::EMPTY;
        self.free_list.push(entity.index());
        self.alive_count -= 1;
        self.bump_structural_epoch();
        true
    }

    pub(crate) fn reserve_entity_shared(&self) -> Entity {
        let index = self.next_index.fetch_add(1, Ordering::Relaxed);
        Entity::new(index, 1)
    }

    pub(crate) fn reservation_cursor(&self) -> &AtomicU32 {
        &self.next_index
    }

    pub(crate) fn materialize_reserved(&mut self) {
        let target = *self.next_index.get_mut() as usize;
        if self.entities.len() == target {
            return;
        }
        debug_assert!(self.entities.len() < target);
        while self.entities.len() < target {
            self.entities.push(EntityMeta {
                generation: 1,
                alive: true,
                archetype_id: ArchetypeId::EMPTY,
                row: u32::MAX,
            });
            self.alive_count += 1;
        }
    }

    /// Insert a previously reserved entity into the empty archetype.
    /// Called during a command flush. No-op if already flushed.
    pub fn flush_reserved_entity(&mut self, entity: Entity) {
        self.materialize_reserved();
        if !self.is_alive(entity) {
            return;
        }
        let meta = self.entities[entity.index() as usize];
        if meta.row != u32::MAX {
            return;
        }
        let row = unsafe {
            // SAFETY: no component data pointers are supplied because the
            // reserved entity is entering the zero-column empty archetype.
            self.archetypes
                .push_row(ArchetypeId::EMPTY, entity, &[], &[])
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
        self.materialize_reserved();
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
        // Preserve a destructor panic while still completing base-row removal
        // and entity metadata finalization below.
        let extra_cleanup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.multi_instance_map.remove_entity(entity);
        }));
        let mut first_panic = extra_cleanup.err();

        // If the entity was reserved but not yet flushed (sentinel row),
        // skip the archetype swap-remove -- it was never inserted.
        if row != u32::MAX {
            let row_removal = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.archetypes.swap_remove_row(archetype_id, row as usize);
            }));
            let swapped = self
                .archetypes
                .get(archetype_id)
                .entities()
                .get(row as usize)
                .copied();
            if let Some(moved_entity) = swapped {
                // The entity that was in the last row got swapped into `row`.
                self.entities[moved_entity.index() as usize].row = row;
            }
            if first_panic.is_none() {
                first_panic = row_removal.err();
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

        if let Some(payload) = first_panic {
            std::panic::resume_unwind(payload);
        }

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
            return entity.generation() == 1
                && entity.index() < self.next_index.load(Ordering::Relaxed);
        }
        let meta = self.entities[index];
        meta.alive && meta.generation == entity.generation()
    }

    pub(crate) fn is_despawning(&self, entity: Entity) -> bool {
        self.despawn_in_progress.contains(&entity)
    }

    /// Return the number of live entities.
    pub fn alive_count(&self) -> u32 {
        self.alive_count + self.next_index.load(Ordering::Relaxed) - self.entities.len() as u32
    }

    /// Iterate over all currently-alive entities.
    pub fn all_entities(&self) -> impl Iterator<Item = Entity> + '_ {
        let pending = self.entities.len() as u32..self.next_index.load(Ordering::Relaxed);
        self.entities
            .iter()
            .enumerate()
            .filter_map(move |(index, meta)| {
                if !meta.alive {
                    return None;
                }
                Some(Entity::new(index as u32, meta.generation))
            })
            .chain(pending.map(|index| Entity::new(index, 1)))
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
    pub fn register_component<T: Send + Sync + 'static>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        let type_id = ComponentTypeId::of::<T>();
        if let Some(info) = self.component_registry.get(type_id) {
            assert!(
                !info.byte_accessible,
                "typed component registration collided with a dynamic component"
            );
            return type_id;
        }

        let type_id = self.component_registry.register::<T>(name);
        self.archetypes
            .register_column(type_id, ColumnRegistration::typed::<T>());
        type_id
    }

    /// Register a `Clone + Send + Sync + 'static` component type, storing clone
    /// glue so that snapshots and recursive entity clones can deep-clone its
    /// columns. Returns the `ComponentTypeId` (idempotent).
    pub fn register_clonable_component<T: Clone + Send + Sync + 'static>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        let type_id = self.component_registry.get_or_register_clone::<T>(name);
        let registration = if self
            .component_registry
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

    /// Run a structural transaction while queuing component add/remove hooks.
    /// Despawn observers remain immediate so they retain their live-storage
    /// contract. The outermost scope flushes queued hooks in mutation order
    /// after `operation` returns.
    pub fn defer_component_hooks<R>(&mut self, operation: impl FnOnce(&mut World) -> R) -> R {
        if self.deferred_component_hooks.is_some() {
            return operation(self);
        }

        self.deferred_component_hooks = Some(VecDeque::new());
        let mut guard = ComponentHookDeferralGuard {
            world: self,
            armed: true,
        };
        let result = operation(self);
        let batches = self
            .deferred_component_hooks
            .take()
            .expect("component hook deferral scope disappeared");
        guard.armed = false;
        for batch in batches {
            self.dispatch_component_hooks(batch.entity, batch.callbacks);
        }
        result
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

    pub(super) fn record_recursive_clone(&mut self, source: Entity, cloned: Entity) {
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
    pub(super) fn fire_clone_observers(&mut self, source: Entity, cloned: Entity) {
        if self.clone_observers.is_empty() {
            return;
        }
        let observers = self.clone_observers.clone();
        for observer in &observers {
            observer(self, source, cloned);
        }
    }
}

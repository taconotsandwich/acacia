use super::*;
use crate::column::{BoxedSource, ByteSource, ComponentSource, OwnedSource};
use crate::component::Component;

pub(super) fn entity_location_in(
    entities: &[EntityMeta],
    next_index: &AtomicU32,
    entity: Entity,
) -> Option<(ArchetypeId, usize)> {
    let index = entity.index() as usize;
    if index >= entities.len() {
        if entity.generation() == 1 && entity.index() < next_index.load(Ordering::Relaxed) {
            return Some((ArchetypeId::EMPTY, u32::MAX as usize));
        }
        return None;
    }
    let meta = entities[index];
    if !meta.alive || meta.generation != entity.generation() {
        return None;
    }
    Some((meta.archetype_id, meta.row as usize))
}

impl World {
    // ------------------------------------------------------------------
    // Accessors
    // ------------------------------------------------------------------

    pub fn archetypes(&self) -> &Archetypes {
        &self.archetypes
    }

    pub(crate) fn entity_location(&self, entity: Entity) -> Option<(ArchetypeId, usize)> {
        entity_location_in(&self.entities, &self.next_index, entity)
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
        let Some((archetype_id, _)) = self.entity_location(entity) else {
            return false;
        };
        self.archetypes.get(archetype_id).has_component(type_id)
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
        let (archetype_id, row) = self.entity_location(entity)?;
        self.archetypes
            .get(archetype_id)
            .column_ptr_at(type_id, row)
    }

    /// Copy the raw bytes of a component into the caller-supplied buffer.
    ///
    /// Returns `Some(component_size)` on success, `None` if the entity is dead,
    /// the component is absent, the type is unregistered, or the component was
    /// registered through the static typed path.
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
        let (archetype_id, row) = self.entity_location(entity)?;
        let info = self.component_registry.get(type_id)?;
        if !info.byte_accessible {
            return None;
        }
        let comp_size = info.layout.size();
        let table = self.archetypes.get(archetype_id);
        if buf_len < comp_size {
            return None;
        }
        let src_ptr = table.column_ptr_at(type_id, row)?;
        unsafe { ptr::copy_nonoverlapping(src_ptr, out_buf, comp_size) };
        Some(comp_size)
    }

    pub(super) fn add_owned_component_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        value: OwnedValue,
    ) -> Result<(), &'static str> {
        if !self.is_alive(entity) {
            return Err("entity is dead");
        }
        let info = self
            .component_registry
            .get(type_id)
            .ok_or("component type not registered")?;
        assert_eq!(
            info.byte_accessible,
            matches!(value, OwnedValue::Bytes(_)),
            "owned value kind does not match component registration"
        );
        let mut source = OwnedSource::new(type_id, value);
        self.add_component_from_source(entity, type_id, &mut source);
        Ok(())
    }

    /// Add or overwrite a byte-registered component. On `Err`, ownership stays
    /// with the caller; on success or unwind after transfer begins, storage owns it.
    pub fn add_component_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        bytes: &[u8],
    ) -> Result<(), &'static str> {
        if !self.is_alive(entity) {
            return Err("entity is dead");
        }

        let info = match self.component_registry.get(type_id) {
            Some(i) => i,
            None => return Err("component type not registered"),
        };

        if !info.byte_accessible {
            return Err("component is not byte accessible");
        }
        if bytes.len() != info.layout.size() {
            return Err("data size mismatch");
        }
        let mut source = ByteSource::new(type_id, bytes);
        self.add_component_from_source(entity, type_id, &mut source);
        Ok(())
    }

    fn add_component_from_source(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        source: &mut dyn ComponentSource,
    ) {
        let (archetype_id, row) = self.entity_location(entity).expect("entity was validated");

        if self.archetypes.get(archetype_id).has_component(type_id) {
            let change = self.change_clock.next();
            {
                let table = self.archetypes.get_mut(archetype_id);
                let (column, changes) = table
                    .column_and_changes_mut(type_id)
                    .expect("column must exist");
                source.swap_into(column.get_mut(), row);
                changes.mark_changed(row, change);
            }
            source.drop_staged();
            return;
        }

        let required = self.resolve_requirements(entity, type_id);
        let mut defaults: SmallVec<[BoxedSource; 8]> = required
            .iter()
            .map(|req| BoxedSource::new(req.type_id, (req.default_fn)()))
            .collect();
        let mut all_new_types = Vec::with_capacity(1 + defaults.len());
        all_new_types.push(type_id);
        all_new_types.extend(defaults.iter().map(ComponentSource::type_id));
        let target_id = self.find_or_create_add_target(archetype_id, &all_new_types, true);
        let mut sources: SmallVec<[&mut dyn ComponentSource; 8]> = SmallVec::new();
        sources.push(source);
        sources.extend(
            defaults
                .iter_mut()
                .map(|source| source as &mut dyn ComponentSource),
        );
        self.move_entity_to_archetype(
            entity,
            archetype_id,
            row as u32,
            target_id,
            &mut sources,
            Some(self.change_clock.next()),
        );

        // Fire on_add hooks: primary first, then requirements.
        let mut hook_types = vec![type_id];
        hook_types.extend(required.iter().map(|req| req.type_id));
        self.fire_on_add_hooks(entity, &hook_types);
    }

    /// Add or overwrite a type-erased component batch with at most one
    /// archetype transition.
    ///
    /// Validation is atomic. On `Err`, no input ownership is transferred.
    pub fn add_components_by_id(
        &mut self,
        entity: Entity,
        components: &[(ComponentTypeId, &[u8])],
    ) -> Result<(), &'static str> {
        if !self.is_alive(entity) {
            return Err("entity is dead");
        }
        if components.is_empty() {
            return Err("component batch is empty");
        }
        for (index, (type_id, bytes)) in components.iter().copied().enumerate() {
            if components[..index]
                .iter()
                .any(|(earlier, _)| *earlier == type_id)
            {
                return Err("component type appears more than once");
            }
            let Some(info) = self.component_registry.get(type_id) else {
                return Err("component type not registered");
            };
            if !info.byte_accessible {
                return Err("component is not byte accessible");
            }
            if bytes.len() != info.layout.size() {
                return Err("data size mismatch");
            }
        }

        let mut staged: SmallVec<[ByteSource<'_>; 8]> = components
            .iter()
            .map(|(type_id, bytes)| ByteSource::new(*type_id, bytes))
            .collect();
        let mut sources: SmallVec<[&mut dyn ComponentSource; 8]> = staged
            .iter_mut()
            .map(|source| source as &mut dyn ComponentSource)
            .collect();
        let hook_types = self.insert_bundle_components(entity, &mut sources);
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
    /// caller must write only a value of the representation registered for
    /// `type_id`: its layout and the drop and clone glue it was registered with.
    pub unsafe fn get_component_ptr_mut_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<*mut u8> {
        let (archetype_id, row) = self.entity_location(entity)?;
        if !self.archetypes.get(archetype_id).has_component(type_id) {
            return None;
        }
        let change = self.change_clock.next();
        let table = self.archetypes.get_mut(archetype_id);
        table.mark_changed(type_id, row, change);
        table
            .column_ptr_at_mut(type_id, row)
            .or_else(|| panic!("component column was checked above"))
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
        let Some((archetype_id, row)) = self.entity_location(entity) else {
            return Err("entity is dead");
        };
        if type_ids.is_empty() {
            return Ok(0);
        }

        let present_types = self.archetypes.get(archetype_id).component_types().to_vec();
        let removed_types = self.plan_component_batch_removal(&present_types, type_ids)?;
        if removed_types.is_empty() {
            return Ok(0);
        }

        let target = self.find_or_create_batch_remove_target(archetype_id, &removed_types);
        let removed_values =
            self.move_entity_without_data(entity, archetype_id, row as u32, target);
        self.finish_component_removals(entity, &removed_types, removed_values);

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
        let Some((archetype_id, row)) = self.entity_location(entity) else {
            return Err("entity is dead");
        };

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
                let retained_types: Vec<ComponentTypeId> = old_types
                    .iter()
                    .filter(|tid| **tid != type_id)
                    .copied()
                    .collect();
                let target = self.archetypes.get_or_insert(&retained_types);
                self.archetypes
                    .cache_remove_edge(archetype_id, type_id, target);
                target
            };

        let removed_values =
            self.move_entity_without_data(entity, archetype_id, row as u32, target_id);
        self.finish_component_removals(entity, &[type_id], removed_values);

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

    pub fn component_registry_mut(&mut self) -> ComponentRegistryMut<'_> {
        ComponentRegistryMut {
            registry: &mut self.component_registry,
            archetypes: &mut self.archetypes,
        }
    }

    /// Iterate all `(Entity, *const u8)` pairs across every archetype that
    /// contains a column for the given `ComponentTypeId`.
    ///
    /// The returned pointers are valid for reads of `component_info.layout.size()`
    /// bytes for the lifetime of the shared borrow on `self`. The iterator retains
    /// this borrow, so the compiler prevents mutation of the world while iterating.
    pub fn iter_component_by_id(
        &self,
        type_id: ComponentTypeId,
    ) -> impl Iterator<Item = (Entity, *const u8)> + '_ {
        self.archetypes.active_ids().iter().flat_map(move |id| {
            let table = self.archetypes.get(*id);
            table
                .get_owned_column(type_id)
                .into_iter()
                .flat_map(move |column| {
                    table
                        .entities()
                        .iter()
                        .enumerate()
                        .map(move |(row, entity)| (*entity, column.ptr_at(row)))
                })
        })
    }

    /// Iterate statically registered components through their typed column.
    /// A dynamically registered component id panics inside `typed_slice_by_id`
    /// rather than silently reinterpreting its bytes.
    pub fn iter_component<T: Component>(&self) -> impl Iterator<Item = (Entity, &T)> + '_ {
        self.archetypes.active_ids().iter().flat_map(move |id| {
            let table = self.archetypes.get(*id);
            table
                .typed_slice::<T>()
                .into_iter()
                .flat_map(move |components| {
                    table
                        .entities()
                        .iter()
                        .enumerate()
                        .map(move |(row, entity)| (*entity, &components[row]))
                })
        })
    }

    /// Iterate all `(Entity, *mut u8)` pairs across every archetype that
    /// contains a column for the given `ComponentTypeId`.
    ///
    /// The returned pointers are valid for writes of `component_info.layout.size()`
    /// bytes until the next structural change to the world. The returned vector is
    /// not tied to any borrow of `self`; the exclusive borrow ends when this function
    /// returns, and the compiler does not enforce the pointers' lifetime. Adding or
    /// removing a component, spawning or despawning an entity, or any other structural
    /// operation that can move or reallocate a component column invalidates the
    /// pointers. The caller must finish using the vector before such a change and must
    /// not hold multiple mutable pointers to the same slot simultaneously.
    ///
    /// Calling this function marks every row of every matching column as changed
    /// before returning, even if the caller never writes through any pointer.
    pub fn iter_component_by_id_mut(&mut self, type_id: ComponentTypeId) -> Vec<(Entity, *mut u8)> {
        let mut result = Vec::new();
        let change = self.change_clock.next();
        let active_len = self.archetypes.active_ids().len();
        for active_index in 0..active_len {
            let id = self.archetypes.active_ids()[active_index];
            let table = self.archetypes.get_mut(id);
            let entities: Vec<Entity> = table.entities().to_vec();
            let Some((column, trackers)) = table.column_and_changes_mut(type_id) else {
                continue;
            };
            for row in 0..entities.len() {
                trackers.mark_changed(row, change);
            }
            for (row, &entity) in entities.iter().enumerate() {
                result.push((entity, column.ptr_at_mut(row)));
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

    pub fn events(&self) -> &Events {
        &self.events
    }

    pub fn events_mut(&mut self) -> &mut Events {
        &mut self.events
    }
}

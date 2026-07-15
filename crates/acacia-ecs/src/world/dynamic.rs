use super::*;

impl World {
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

        // This scalar API does not forbid a source pointer into world storage.
        // Copy it before an overwrite drop or target-column growth can
        // invalidate the caller's pointer. Staging has no drop glue because
        // ownership transfers onward to the destination slot.
        let mut staged_data = BlobVec::new(info.layout, None, None);
        unsafe { staged_data.push(data) };
        let data = staged_data.data_ptr();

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
        let removed_values = self.stage_removed_component_values(
            meta.archetype_id,
            meta.row as usize,
            &removed_types,
        );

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

        let removed_values = self.stage_removed_component_values(archetype_id, row, &[type_id]);

        self.move_entity_to_archetype(entity, archetype_id, row as u32, target_id, &[], None);
        drop(removed_values);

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
}

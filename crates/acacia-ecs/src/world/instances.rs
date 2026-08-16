use super::*;

impl World {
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
    pub fn add_instance<T: Send + Sync + 'static>(&mut self, entity: Entity, value: T) -> usize {
        let location = self.entity_location(entity);
        assert!(location.is_some(), "entity is not alive");
        let (archetype_id, _) = location.expect("entity location checked above");

        let base_id = ComponentTypeId::of::<T>();
        assert!(
            self.component_registry.get(base_id).is_some(),
            "component type not registered"
        );

        // If the entity does NOT have the base component yet, use normal add.
        if !self.archetypes.get(archetype_id).has_component(base_id) {
            self.add_component(entity, value);
            return 0;
        }

        // Entity already has the base component — store extra in side-table.
        // Ensure the type is registered with the multi-instance map.
        let registration = self.archetypes.column_registration(base_id).clone();
        self.multi_instance_map.register(base_id, registration);

        let extra_index = self
            .multi_instance_map
            .push_extra_typed(entity, base_id, value);

        // Fire on_add hooks for the base type so hooks see all instances.
        self.fire_on_add_hooks(entity, &[base_id]);

        // Return the overall instance index (base is 0, extras start at 1).
        extra_index + 1
    }

    /// Get all instances of component `T` on `entity`. The first element is
    /// always the base (archetype) instance. Returns an empty vec if the entity
    /// has no `T` at all.
    pub fn get_instances<T: 'static>(&self, entity: Entity) -> Vec<&T> {
        let Some((archetype_id, row)) = self.entity_location(entity) else {
            return Vec::new();
        };

        let base_id = ComponentTypeId::of::<T>();
        let table = self.archetypes.get(archetype_id);

        let mut result = Vec::new();

        // Base instance from archetype.
        if !table.has_component(base_id) {
            return Vec::new();
        }
        let value = table
            .typed_slice::<T>()
            .expect("typed multi-instance access resolved to a raw component column")
            .get(row)
            .expect("component row is out of bounds");
        result.push(value);

        // Extra instances from side-table.
        if let Some(values) = self
            .multi_instance_map
            .get_typed_extras::<T>(entity, base_id)
        {
            result.extend(values);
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

        // Resolve each base column once, then walk its typed slice.
        for &archetype_id in self.archetypes.active_ids() {
            let table = self.archetypes.get(archetype_id);
            if !table.has_component(base_id) {
                continue;
            }
            let values = table
                .typed_slice::<T>()
                .expect("typed multi-instance iteration resolved to a raw component column");
            result.extend(table.entities().iter().copied().zip(values));
        }

        // Collect extra instances from side-table.
        for (entity, values) in self
            .multi_instance_map
            .iter_typed_extras_for_type::<T>(base_id)
        {
            result.extend(values.iter().map(|value| (entity, value)));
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
    /// component data of the representation registered for `type_id`: its
    /// layout and the drop and clone glue it was registered with. A value with
    /// drop glue must already be in [`std::mem::ManuallyDrop`] (or have
    /// otherwise had its ownership relinquished) before this call. The caller
    /// may reclaim it after a returned `Err`, but not after success or unwind.
    /// It must not alias another owned value, including one in another world or
    /// subobject. Direct same-type element pointers into this world are rejected
    /// at runtime; the caller guarantees all other alias cases are absent.
    pub unsafe fn add_instance_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        data: *const u8,
        data_len: usize,
    ) -> Result<usize, &'static str> {
        let Some((archetype_id, _)) = self.entity_location(entity) else {
            return Err("entity is dead");
        };

        let info = match self.component_registry.get(type_id) {
            Some(i) => i,
            None => return Err("component type not registered"),
        };

        if data_len != info.layout.size() {
            return Err("data size mismatch");
        }
        if data.is_null() {
            return Err("component data pointer is null");
        }

        // If the entity does NOT have the base component yet, use normal add.
        if !self.archetypes.get(archetype_id).has_component(type_id) {
            // SAFETY: this function carries the same representation and
            // ownership contract through to the base-component insertion.
            unsafe { self.add_component_by_id(entity, type_id, data, data_len)? };
            return Ok(0);
        }

        // Entity already has the base component — store extra in side-table.
        let layout = info.layout;
        let drop_fn = info.drop_fn.clone();
        let clone_fn = info.clone_fn.clone();
        if drop_fn.is_some() && self.component_data_aliases_world(type_id, data) {
            return Err("component data aliases world storage");
        }
        // SAFETY: the caller supplies the registered representation; the
        // checks above validate its size and non-null pointer and reject
        // same-type world aliases for values with drop glue.
        let value = unsafe {
            OwnedErasedValue::from_bytes(
                layout,
                drop_fn,
                clone_fn,
                std::slice::from_raw_parts(data, layout.size()),
            )
        };
        let registration = self.archetypes.column_registration(type_id).clone();
        self.multi_instance_map.register(type_id, registration);

        let extra_index = self
            .multi_instance_map
            .push_extra_erased(entity, type_id, value);

        self.fire_on_add_hooks(entity, &[type_id]);

        Ok(extra_index + 1)
    }

    /// Get the total number of instances of a component on an entity (base + extras).
    /// Returns 0 if the entity is dead or has no such component.
    pub fn get_instance_count_by_id(&self, entity: Entity, type_id: ComponentTypeId) -> usize {
        let Some((archetype_id, _)) = self.entity_location(entity) else {
            return 0;
        };
        if !self.archetypes.get(archetype_id).has_component(type_id) {
            return 0;
        }
        1 + self.multi_instance_map.extra_count(entity, type_id)
    }

    /// Read a specific instance of a component into the caller-provided buffer.
    /// Instance index 0 is the base (archetype) instance; index > 0 are extras.
    ///
    /// # Safety
    ///
    /// `out_buf` must be non-null and valid for at least `buf_len` writable
    /// bytes, including when the registered component is zero-sized. It must
    /// not overlap the selected component value.
    pub unsafe fn get_instance_by_id(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
        instance_index: usize,
        out_buf: *mut u8,
        buf_len: usize,
    ) -> Result<(), String> {
        let Some((archetype_id, row)) = self.entity_location(entity) else {
            return Err("entity is dead".to_owned());
        };
        let info = match self.component_registry.get(type_id) {
            Some(i) => i,
            None => return Err("component type not registered".to_owned()),
        };
        if !info.byte_accessible {
            return Err(format!("component '{}' is not byte-accessible", info.name));
        }
        let comp_size = info.layout.size();
        if buf_len < comp_size {
            return Err("buffer too small".to_owned());
        }

        if !self.archetypes.get(archetype_id).has_component(type_id) {
            return Err("component not found".to_owned());
        }

        if instance_index == 0 {
            // Base instance from archetype.
            let src_ptr = self
                .archetypes
                .get(archetype_id)
                .column_ptr_at(type_id, row)
                .ok_or_else(|| "component not found".to_owned())?;
            // SAFETY: `src_ptr` is the initialized registered row, `out_buf`
            // satisfies this function's writable and non-overlap contract, and
            // the validated buffer length covers `comp_size` bytes.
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
                    // SAFETY: `src_ptr` is the initialized checked extra row,
                    // `out_buf` satisfies this function's writable and
                    // non-overlap contract, and its length covers `comp_size`.
                    unsafe { ptr::copy_nonoverlapping(src_ptr, out_buf, comp_size) };
                    Ok(())
                }
                None => Err("instance index out of range".to_owned()),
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
}

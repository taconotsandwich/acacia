use super::*;

impl World {
    // ------------------------------------------------------------------
    // Component CRUD
    // ------------------------------------------------------------------

    /// Add (or overwrite) a component value on an entity.
    ///
    /// # Panics
    ///
    /// Panics if the entity is not alive or if the component type has not been
    /// registered.
    pub fn add_component<T: Send + Sync + 'static>(&mut self, entity: Entity, value: T) {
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
            // Install the replacement before running the old destructor so an
            // unwind always leaves a live value in world storage.
            let old = unsafe { ptr::replace(dst as *mut T, value) };
            table.mark_changed(type_id, row, change);
            drop(old);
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

        // SAFETY: `T` is Send + Sync and every required default was installed
        // through a contract-preserving registry path. The local values and
        // buffers remain alive throughout the move.
        unsafe {
            self.move_entity_to_archetype(
                entity,
                archetype_id,
                row as u32,
                target_id,
                &extra_components,
                Some(self.change_clock.next()),
            );
        }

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

        // SAFETY: the unsafe bundle contract covers explicit values, and
        // required defaults come from contract-preserving registry paths. All
        // source storage remains alive throughout the move.
        unsafe {
            self.move_entity_to_archetype(
                entity,
                old_archetype_id,
                old_row,
                target_id,
                &extra_components,
                Some(change),
            );
        }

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
                                byte_accessible: src.byte_accessible,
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

        // SAFETY: no new component pointers are supplied during removal.
        unsafe {
            self.move_entity_to_archetype(entity, archetype_id, row as u32, target_id, &[], None);
        }
        self.finish_component_removals(entity, &[type_id], removed_values);

        if !self.is_alive(entity) || self.has_component_by_id(entity, type_id) {
            return true;
        }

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
}

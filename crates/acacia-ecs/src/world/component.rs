use super::*;
use crate::column::{BoxedSource, ComponentSource, TypedColumn, TypedSource};
use crate::query::fetch::RowMark;
use crate::query::mark_on_write::MutRef;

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
        let location = self.entity_location(entity);
        assert!(location.is_some(), "entity is not alive");
        let (archetype_id, row) = location.expect("entity location checked above");

        let type_id = ComponentTypeId::of::<T>();
        assert!(
            self.component_registry.get(type_id).is_some(),
            "component type not registered"
        );

        // If the archetype already has this component, overwrite in-place.
        if self.archetypes.get(archetype_id).has_component(type_id) {
            let change = self.resources.clock.next();
            let table = self.archetypes.get_mut(archetype_id);
            let destination = table
                .typed_slice_mut_by_id::<T>(type_id)
                .expect("typed add resolved to a non-typed component column")
                .get_mut(row)
                .expect("component row is out of bounds");
            // Install the replacement before running the old destructor so an
            // unwind always leaves a live value in world storage.
            let old = core::mem::replace(destination, value);
            table.mark_changed(type_id, row, change);
            drop(old);
            return;
        }

        let mut value = TypedSource::new(value);
        self.add_missing_component_from_source(entity, archetype_id, row, type_id, &mut value);
    }

    pub(super) fn add_missing_component_from_source(
        &mut self,
        entity: Entity,
        archetype_id: ArchetypeId,
        row: usize,
        type_id: ComponentTypeId,
        source: &mut dyn ComponentSource,
    ) {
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
        sources.extend(defaults.iter_mut().map(|source| source as &mut dyn ComponentSource));
        self.move_entity_to_archetype(
            entity,
            archetype_id,
            row as u32,
            target_id,
            &mut sources,
            Some(self.resources.clock.next()),
        );

        // Fire on_add hooks: primary first, then requirements.
        let mut hook_types = vec![type_id];
        hook_types.extend(required.iter().map(|req| req.type_id));
        self.fire_on_add_hooks(entity, &hook_types);
    }

    /// Insert all values from one typed bundle with at most one archetype transition.
    ///
    /// Hook dispatch is deliberately separate so a hook can panic or re-enter
    /// the world only after storage ownership has transferred.
    ///
    pub(crate) fn insert_bundle_components(
        &mut self,
        entity: Entity,
        sources: &mut [&mut dyn ComponentSource],
    ) -> SmallVec<[ComponentTypeId; 16]> {
        let location = self.entity_location(entity);
        assert!(location.is_some(), "entity is not alive");
        let (old_archetype_id, old_row) = location.expect("entity location checked above");
        assert!(!sources.is_empty(), "bundle must not be empty");
        let source_types: SmallVec<[ComponentTypeId; 16]> = sources.iter().map(|source| source.type_id()).collect();

        for (index, &type_id) in source_types.iter().enumerate() {
            assert!(
                !source_types[..index].contains(&type_id),
                "bundle contains the same component type more than once"
            );
            assert!(
                self.component_registry.get(type_id).is_some(),
                "component type not registered"
            );
        }

        let old_types: Vec<ComponentTypeId> = self.archetypes.get(old_archetype_id).component_types().to_vec();
        let mut present: SmallVec<[ComponentTypeId; 32]> = old_types.iter().copied().collect();
        let mut new_types: SmallVec<[ComponentTypeId; 16]> = SmallVec::new();
        let mut required_defaults: SmallVec<[ResolvedRequirement; 8]> = SmallVec::new();
        let mut hook_types: SmallVec<[ComponentTypeId; 16]> = SmallVec::new();

        // Simulate the tuple's previous left-to-right insertion semantics while
        // only calculating storage once. An explicit value later in the bundle
        // replaces a default introduced by an earlier requirement.
        for &type_id in &source_types {
            if present.contains(&type_id) {
                continue;
            }

            present.push(type_id);
            new_types.push(type_id);
            hook_types.push(type_id);

            let has_requirements = self
                .component_registry
                .get(type_id)
                .is_some_and(|info| !info.required_components.is_empty());
            if !has_requirements {
                continue;
            }

            let present_set: HashSet<ComponentTypeId> = present.iter().copied().collect();
            let required = self.resolve_requirements_from_types(&present_set, type_id);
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
            assert_ne!(old_row, u32::MAX as usize, "reserved entity has no component row");
            let change = self.resources.clock.next();
            for (source, &type_id) in sources.iter_mut().zip(&source_types) {
                if old_types.contains(&type_id) {
                    let table = self.archetypes.get_mut(old_archetype_id);
                    let (column, changes) = table
                        .column_and_changes_mut(type_id)
                        .expect("component column must exist");
                    source.swap_into(column.get_mut(), old_row);
                    changes.mark_changed(old_row, change);
                }
            }
            for source in sources.iter_mut() {
                source.drop_staged();
            }
            return hook_types;
        }

        let change = self.resources.clock.next();

        let mut defaults: SmallVec<[BoxedSource; 8]> = SmallVec::new();
        for requirement in &required_defaults {
            if source_types.contains(&requirement.type_id) {
                continue;
            }
            defaults.push(BoxedSource::new(requirement.type_id, (requirement.default_fn)()));
        }

        let target_id = self.find_or_create_add_target(old_archetype_id, &new_types, false);

        // Replace existing values in place before the move. The move then
        // carries their original Added cursor and this new Changed cursor into
        // the destination archetype instead of misclassifying replacements as
        // newly added components.
        if old_row != u32::MAX as usize {
            for (source, &type_id) in sources.iter_mut().zip(&source_types) {
                if old_types.contains(&type_id) {
                    let table = self.archetypes.get_mut(old_archetype_id);
                    let (column, changes) = table
                        .column_and_changes_mut(type_id)
                        .expect("component column must exist");
                    source.swap_into(column.get_mut(), old_row);
                    changes.mark_changed(old_row, change);
                }
            }
        }

        let mut added: SmallVec<[&mut dyn ComponentSource; 16]> = sources
            .iter_mut()
            .zip(&source_types)
            .filter(|(_, type_id)| !old_types.contains(type_id))
            .map(|(source, _)| &mut **source as &mut dyn ComponentSource)
            .collect();
        added.extend(defaults.iter_mut().map(|source| source as &mut dyn ComponentSource));
        self.move_entity_to_archetype(
            entity,
            old_archetype_id,
            old_row as u32,
            target_id,
            &mut added,
            Some(change),
        );
        drop(added);
        for (source, &type_id) in sources.iter_mut().zip(&source_types) {
            if old_types.contains(&type_id) {
                source.drop_staged();
            }
        }

        hook_types
    }

    /// Finish a successful bulk bundle insertion after its source values have
    /// transferred ownership to the world.
    pub(crate) fn finish_bundle_insert(&mut self, entity: Entity, hook_types: &[ComponentTypeId]) {
        self.fire_on_add_hooks(entity, hook_types);
    }

    /// Remove a component from an entity. Returns true if the component was
    /// present and removed.
    pub fn remove_component<T: 'static>(&mut self, entity: Entity) -> bool {
        let Some((archetype_id, row)) = self.entity_location(entity) else {
            return false;
        };

        let type_id = ComponentTypeId::of::<T>();

        if !self.archetypes.get(archetype_id).has_component(type_id) {
            return false;
        }

        // Check removal guards.
        let cascade_ids = match self.check_removal_guards(entity, type_id) {
            Ok(ids) => ids,
            Err(_) => return false,
        };

        // Determine target archetype (without the removed component).
        let target_id = if let Some(cached) = self.archetypes.find_remove_target(archetype_id, type_id) {
            cached
        } else {
            let old_types = self.archetypes.get(archetype_id).component_types().to_vec();
            let retained_types: Vec<ComponentTypeId> =
                old_types.iter().filter(|tid| **tid != type_id).copied().collect();
            let target = self.archetypes.get_or_insert(&retained_types);
            self.archetypes.cache_remove_edge(archetype_id, type_id, target);
            target
        };

        let removed_values = self.move_entity_without_data(entity, archetype_id, row as u32, target_id);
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
    pub fn get_component<T: 'static>(&self, entity: Entity) -> Option<Borrow<'_, T>> {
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
    ) -> Option<Borrow<'_, T>> {
        self.get_component_by_id(entity, type_id.value())
    }

    pub(crate) fn get_component_by_id<T: 'static>(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<Borrow<'_, T>> {
        let (archetype_id, row) = self.entity_location(entity)?;
        let table = self.archetypes.get(archetype_id);
        let column = table.typed_slice_by_id::<T>(type_id)?;
        (row < column.len()).then(|| Borrow::map(column, |values| &values[row]))
    }

    /// Overwrite `component` on rows of one table, marking every row changed
    /// at one cursor, as one run of a mutable query does: the batch form of
    /// [`get_component_mut`](Self::get_component_mut) for callers that
    /// already located their rows.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) fn write_table_rows<T: Copy + 'static>(
        &mut self,
        archetype: ArchetypeId,
        component: ComponentTypeId,
        rows: &[(usize, T)],
    ) {
        let cursor = self.resources.clock.next();
        self.archetypes.get_mut(archetype).write_rows(component, rows, cursor);
    }

    /// Overwrite `component` on rows of several tables across the worker
    /// pool, marking every row changed at one cursor. `tables` names each
    /// table once, in ascending id order.
    #[cfg(all(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        feature = "parallel",
        not(target_arch = "wasm32")
    ))]
    pub(crate) fn write_tables_rows<T: Copy + Send + Sync + 'static>(
        &mut self,
        component: ComponentTypeId,
        tables: &[(ArchetypeId, Vec<(usize, T)>)],
    ) {
        use rayon::prelude::*;
        let cursor = self.resources.clock.next();
        let mut pending = tables.iter().peekable();
        let targets: Vec<_> = self
            .archetypes
            .tables_mut()
            .iter_mut()
            .enumerate()
            .filter_map(|(index, table)| {
                let (_, rows) = pending.next_if(|(id, _)| id.0 as usize == index)?;
                Some((table, rows.as_slice()))
            })
            .collect();
        targets
            .into_par_iter()
            .for_each(|(table, rows)| table.write_rows(component, rows, cursor));
    }

    /// Read a component through exclusive access. Unlike `get_component` this
    /// takes no lock, whose atomics wait for all pending stores to reach memory.
    /// Unlike `get_component_mut` it cannot write.
    pub fn read_component<T: 'static>(&mut self, entity: Entity) -> Option<&T> {
        let (archetype_id, row) = self.entity_location(entity)?;
        let table = self.archetypes.get_mut(archetype_id);
        table.typed_slice_mut_by_id::<T>(ComponentTypeId::of::<T>())?.get(row)
    }

    /// Get a component on an entity for writing. The row is marked changed on
    /// its first write.
    pub fn get_component_mut<T: 'static>(&mut self, entity: Entity) -> Option<MutRef<'_, T>> {
        self.get_component_mut_by_id(entity, ComponentTypeId::of::<T>())
    }

    /// [`get_component_mut`](Self::get_component_mut) for a caller that holds
    /// the component's id. The clock stands still when the entity's table does
    /// not store the component.
    pub(crate) fn get_component_mut_by_id<T: 'static>(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<MutRef<'_, T>> {
        let (archetype_id, row) = self.entity_location(entity)?;
        let (column, trackers) = self.archetypes.get_mut(archetype_id).column_and_changes_mut(type_id)?;
        let value = column
            .get_mut()
            .as_any_mut()
            .downcast_mut::<TypedColumn<T>>()
            .expect("typed get resolved to a non-typed component column")
            .as_mut_slice()
            .get_mut(row)?;
        let mark = RowMark::new(trackers, row, self.resources.clock.next_exclusive());
        Some(MutRef::new(value, mark))
    }

    /// Borrow shared typed slices for `T` across every archetype, enabling
    /// lock-free `&T` lookups by `Entity` for the lifetime of the view.
    pub fn component_view<T: 'static>(&self) -> ComponentView<'_, T> {
        let tables = self
            .archetypes
            .tables_slice()
            .iter()
            .map(|table| table.borrow_typed_slice::<T>())
            .collect();
        ComponentView { world: self, tables }
    }

    /// Borrow exclusive typed slices for `T` across every archetype, enabling
    /// `&T` lookups and lookups that mark a row changed on its first write, by
    /// `Entity`, disjointly from other component types and resources.
    pub fn component_view_mut<T: 'static>(&self) -> ComponentViewMut<'_, T> {
        let tables = self
            .archetypes
            .tables_slice()
            .iter()
            .map(|table| table.borrow_typed_slice_mut::<T>())
            .collect();
        ComponentViewMut {
            world: self,
            type_id: ComponentTypeId::of::<T>(),
            tables,
        }
    }
}

/// Shared column borrows of component `T` across every archetype in a `World`.
pub struct ComponentView<'w, T: 'static> {
    world: &'w World,
    tables: Vec<Option<Borrow<'w, [T]>>>,
}

impl<'w, T: 'static> ComponentView<'w, T> {
    #[inline]
    pub fn get(&self, entity: Entity) -> Option<&T> {
        let (archetype_id, row) = self.world.entity_location(entity)?;
        self.tables.get(archetype_id.0 as usize)?.as_deref()?.get(row)
    }

    #[inline]
    pub fn as_ref(&self) -> ComponentRef<'_, 'w, T> {
        ComponentRef::Shared(self)
    }
}

/// Exclusive column borrows of component `T` across every archetype in a `World`.
pub struct ComponentViewMut<'w, T: 'static> {
    world: &'w World,
    type_id: ComponentTypeId,
    tables: Vec<Option<crate::borrow::BorrowMut<'w, [T]>>>,
}

impl<'w, T: 'static> ComponentViewMut<'w, T> {
    #[inline]
    pub fn get(&self, entity: Entity) -> Option<&T> {
        let (archetype_id, row) = self.world.entity_location(entity)?;
        self.tables.get(archetype_id.0 as usize)?.as_deref()?.get(row)
    }

    /// The entity's `T`, marked changed on its first write.
    #[inline]
    pub fn get_mut(&mut self, entity: Entity) -> Option<MutRef<'_, T>> {
        let (archetype_id, row) = self.world.entity_location(entity)?;
        let value = self
            .tables
            .get_mut(archetype_id.0 as usize)?
            .as_deref_mut()?
            .get_mut(row)?;
        let change_trackers = self
            .world
            .archetypes
            .get(archetype_id)
            .change_trackers(self.type_id)
            .expect("component change tracker must exist");
        let mark = RowMark::new(change_trackers, row, self.world.next_change_cursor());
        Some(MutRef::new(value, mark))
    }

    #[inline]
    pub fn as_ref(&self) -> ComponentRef<'_, 'w, T> {
        ComponentRef::Mut(self)
    }
}

/// Read-only view handle borrowing either a [`ComponentView`] or [`ComponentViewMut`].
pub enum ComponentRef<'a, 'w, T: 'static> {
    Shared(&'a ComponentView<'w, T>),
    Mut(&'a ComponentViewMut<'w, T>),
}

impl<T: 'static> Clone for ComponentRef<'_, '_, T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: 'static> Copy for ComponentRef<'_, '_, T> {}

impl<'a, T: 'static> ComponentRef<'a, '_, T> {
    #[inline]
    pub fn get(self, entity: Entity) -> Option<&'a T> {
        match self {
            Self::Shared(view) => view.get(entity),
            Self::Mut(view) => view.get(entity),
        }
    }
}

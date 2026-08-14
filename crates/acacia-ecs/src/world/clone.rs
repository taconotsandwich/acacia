use super::*;

impl World {
    // ------------------------------------------------------------------
    // Entity cloning
    // ------------------------------------------------------------------

    /// Clone a single entity without its children. Copies authored component
    /// data while leaving hierarchy edges and inherited activity to the caller.
    pub(crate) fn clone_single_entity(
        &mut self,
        source: Entity,
        component_type_ids: &[ComponentTypeId],
    ) -> Entity {
        let cloned = self.spawn();
        self.clone_components_onto(source, cloned, component_type_ids);
        cloned
    }

    pub(crate) fn cloned_component_type_ids(&self, source: Entity) -> Vec<ComponentTypeId> {
        use crate::disable::DisabledByParent;
        use crate::hierarchy::{Children, Parent};

        let parent_type_id = ComponentTypeId::of::<Parent>();
        let children_type_id = ComponentTypeId::of::<Children>();
        let disabled_by_parent_type_id = ComponentTypeId::of::<DisabledByParent>();
        let (archetype_id, _) = self
            .entity_location(source)
            .expect("source entity is not alive");
        let archetype = self.archetypes.get(archetype_id);

        archetype
            .component_types()
            .iter()
            .copied()
            .filter(|type_id| {
                *type_id != parent_type_id
                    && *type_id != children_type_id
                    && *type_id != disabled_by_parent_type_id
            })
            .filter(|type_id| self.component_registry.get(*type_id).is_some())
            .filter(|type_id| archetype.get_column(*type_id).is_some())
            .collect()
    }

    pub(crate) fn unclonable_component_name(
        &self,
        component_type_ids: &[ComponentTypeId],
    ) -> Option<&'static str> {
        component_type_ids.iter().copied().find_map(|type_id| {
            let info = self
                .component_registry
                .get(type_id)
                .expect("clone component selector only returns registered components");
            info.clone_fn.is_none().then_some(info.name)
        })
    }

    /// Copy `source`'s authored component data onto the already-alive `cloned`
    /// entity: deep-copying heap-owning components via their `clone_fn`, skipping
    /// hierarchy edges (rebuilt by the caller), then recording the recursive-clone
    /// mapping and firing clone observers.
    ///
    /// `cloned` may be a reserved-but-unflushed entity (row sentinel): the
    /// `add_component_by_id` calls below materialize it into its archetype, so a
    /// caller that reserved an id up front (deferred instantiate) can have a
    /// prototype cloned onto that exact id.
    pub(crate) fn clone_components_onto(
        &mut self,
        source: Entity,
        cloned: Entity,
        component_type_ids: &[ComponentTypeId],
    ) {
        for &type_id in component_type_ids {
            let (layout, clone_fn, drop_fn, name) = {
                let info = self
                    .component_registry
                    .get(type_id)
                    .expect("clone component selector only returns registered components");
                (info.layout, info.clone_fn, info.drop_fn, info.name)
            };
            let size = layout.size();

            let (source_archetype_id, source_row) = self
                .entity_location(source)
                .expect("source entity is not alive");
            let src_table = self.archetypes.get(source_archetype_id);
            let Some(src_ptr) = src_table.column_ptr_at(type_id, source_row) else {
                continue;
            };

            match clone_fn {
                Some(_) => {
                    let mut staged = BlobVec::new(layout, drop_fn, clone_fn);
                    // SAFETY: Registry metadata identifies a
                    // `Send + Sync + 'static` representation, and `src_ptr`
                    // addresses one live value in the source column. Clone glue
                    // creates an independent value in aligned staging storage.
                    unsafe { staged.push_clone(src_ptr) };
                    let staged_ptr = staged.data_ptr();
                    // Disarm the staging destructor before ownership can
                    // transfer or unwind. The allocation itself remains live
                    // until the call returns.
                    staged.swap_remove_forget(0);
                    // SAFETY: `staged_ptr` addresses the independently owned
                    // clone produced with this registration's layout and glue;
                    // staging has relinquished ownership before insertion.
                    let result = unsafe {
                        self.add_component_by_id(cloned, type_id, staged_ptr, size)
                    };
                    if result.is_err() {
                        // The raw insertion contract leaves ownership with the
                        // caller on `Err`, so release the independent clone.
                        if let Some(drop_fn) = drop_fn {
                            unsafe { drop_fn(staged_ptr.cast_mut()) };
                        }
                    }
                }
                None => panic!(
                    "cannot clone component '{}' without clone_fn; register it with World::register_clonable_component",
                    name
                ),
            }
        }

        self.record_recursive_clone(source, cloned);

        // Let registered observers rewrite the freshly-populated clone (e.g. give
        // a cloned script a fresh managed shell). Hierarchy components are still
        // unset at this point; the caller rebuilds them next.
        self.fire_clone_observers(source, cloned);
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
            next_index: AtomicU32::new(self.next_index.load(Ordering::Relaxed)),
            entity_ids: self.entity_ids.clone(),
            id_to_entity: self.id_to_entity.clone(),
            archetypes: self.archetypes.clone_deep(),
            component_registry: self.component_registry.clone(),
            resources: Resources::new(),
            events: Events::new(),
            on_add_hooks: HashMap::new(),
            on_remove_hooks: HashMap::new(),
            deferred_component_hooks: None,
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

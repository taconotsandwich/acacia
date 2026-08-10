use super::*;

impl World {
    // ------------------------------------------------------------------
    // Entity cloning
    // ------------------------------------------------------------------

    /// Clone a single entity without its children. Copies authored component
    /// data while leaving hierarchy edges and inherited activity to the caller.
    pub(crate) fn clone_single_entity(&mut self, source: Entity) -> Entity {
        let cloned = self.spawn();
        self.clone_components_onto(source, cloned);
        cloned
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
    pub(crate) fn clone_components_onto(&mut self, source: Entity, cloned: Entity) {
        use crate::disable::DisabledByParent;
        use crate::hierarchy::{Children, Parent};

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

            // Clone the source into a temporary buffer. Clone glue constructs an
            // independent value; components without drop glue can be copied
            // byte-for-byte because they cannot own resources that need release.
            // Droppable components without clone glue are rejected below.
            let mut buf = vec![0u8; size];
            let src_meta = self.entities[source.index() as usize];
            let src_table = self.archetypes.get(src_meta.archetype_id);
            if let Some(col) = src_table.get_column(type_id) {
                let src_ptr = col.get(src_meta.row as usize);
                match (clone_fn, info.drop_fn) {
                    (Some(f), _) => unsafe { f(src_ptr, buf.as_mut_ptr()) },
                    (None, None) => unsafe {
                        ptr::copy_nonoverlapping(src_ptr, buf.as_mut_ptr(), size)
                    },
                    (None, Some(_)) => panic!(
                        "cannot clone component '{}' without clone_fn; register it with World::register_clonable_component",
                        info.name
                    ),
                }
            } else {
                continue;
            }

            // `add_component_by_id` byte-copies `buf` into the clone's column,
            // which becomes the owner of whatever the bytes point at (the cloned
            // heap for a glued type, or the copied value for a POD type). `buf`
            // is left holding a stale byte copy, so it must NOT run the
            // component's drop glue. Being a plain `Vec<u8>`, `buf` frees only
            // its own byte buffer when it drops here, which is exactly the
            // move-out semantics we want.
            unsafe {
                let _ = self.add_component_by_id(cloned, type_id, buf.as_ptr(), size);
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

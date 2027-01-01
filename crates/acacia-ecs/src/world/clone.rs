use super::*;
use acacia_core::CloneBehavior;

impl World {
    // ------------------------------------------------------------------
    // Entity cloning
    // ------------------------------------------------------------------

    /// Clone a single entity without its children. Copies authored component
    /// data while leaving hierarchy edges and inherited activity to the caller.
    pub(crate) fn clone_single_entity(&mut self, source: Entity, component_type_ids: &[ComponentTypeId]) -> Entity {
        let cloned = self.spawn();
        self.clone_components_onto(source, cloned, component_type_ids);
        cloned
    }

    /// The components a clone of `source` carries over: every stored
    /// component but those declared skip, which the copy goes without.
    pub(crate) fn cloned_component_type_ids(&self, source: Entity) -> Vec<ComponentTypeId> {
        let (archetype_id, _) = self.entity_location(source).expect("source entity is not alive");
        let archetype = self.archetypes.get(archetype_id);

        archetype
            .component_types()
            .iter()
            .copied()
            .filter(|type_id| {
                self.component_registry
                    .get(*type_id)
                    .is_some_and(|info| info.clone_behavior != CloneBehavior::Skip)
            })
            .filter(|type_id| archetype.get_column(*type_id).is_some())
            .collect()
    }

    /// Whether a clone of an ancestor leaves `entity` out: one of its
    /// components is declared skip_entity. Such an entity is made by a
    /// system from its parent's data, so a node save leaves it out too.
    pub fn is_left_out_of_copies(&self, entity: Entity) -> bool {
        let Some((archetype_id, _)) = self.entity_location(entity) else {
            return false;
        };
        self.archetypes
            .get(archetype_id)
            .component_types()
            .iter()
            .any(|type_id| {
                self.component_registry
                    .get(*type_id)
                    .is_some_and(|info| info.clone_behavior == CloneBehavior::SkipEntity)
            })
    }

    /// The first of `component_type_ids` that refuses to be copied: one
    /// declared never, or skip_entity on the entity being cloned itself.
    pub(crate) fn unclonable_component_name(&self, component_type_ids: &[ComponentTypeId]) -> Option<&'static str> {
        component_type_ids.iter().copied().find_map(|type_id| {
            let info = self
                .component_registry
                .get(type_id)
                .expect("clone component selector only returns registered components");
            (info.clone_behavior != CloneBehavior::Copy).then_some(info.name)
        })
    }

    /// Copy `source`'s authored component data onto the already-alive `cloned`
    /// entity: deep-copying heap-owning components via their row cloner, leaving
    /// out components declared skip (hierarchy edges among them, rebuilt by the
    /// caller), then recording the recursive-clone mapping and firing clone
    /// observers.
    ///
    /// `cloned` may be a reserved-but-unflushed entity (row sentinel): the
    /// `add_component_by_id` calls below materialize it into its archetype, so a
    /// caller that reserved an id up front (deferred instantiate) can have a
    /// prototype cloned onto that exact id.
    #[expect(clippy::disallowed_methods, reason = "a clone carries each component's enable bit")]
    pub(crate) fn clone_components_onto(
        &mut self,
        source: Entity,
        cloned: Entity,
        component_type_ids: &[ComponentTypeId],
    ) {
        for &type_id in component_type_ids {
            let name = {
                let info = self
                    .component_registry
                    .get(type_id)
                    .expect("clone component selector only returns registered components");
                info.name
            };
            let staged = {
                let (source_archetype_id, source_row) =
                    self.entity_location(source).expect("source entity is not alive");
                let src_table = self.archetypes.get(source_archetype_id);
                let Some(source_column) = src_table.get_owned_column(type_id) else {
                    continue;
                };
                self.archetypes
                    .column_registration(type_id)
                    .clone_row(&source_column, source_row)
                    .unwrap_or_else(|| panic!("cannot clone component '{name}': its type refuses to be copied"))
            };
            let enabled = self.is_instance_enabled_by_id(source, type_id, 0);
            let _ = self.add_owned_component_by_id(cloned, type_id, staged);
            self.set_instance_enabled_by_id(cloned, type_id, 0, enabled);
            let extras = self.multi_instance_map.clone_extras(source, cloned, type_id);
            for _ in 0..extras {
                self.fire_on_add_hooks(cloned, &[type_id]);
            }
        }

        self.record_recursive_clone(source, cloned);

        // Let registered observers rewrite the freshly-populated clone (e.g. give
        // a cloned script a fresh managed shell). Hierarchy components are still
        // unset at this point; the caller rebuilds them next.
        self.fire_clone_observers(source, cloned);
    }

    /// Redirect the entities every copy in the current recursive-clone scope
    /// holds: a target the scope copied becomes its copy, any other target
    /// stays. Runs once the whole subtree exists, so a reference to a sibling
    /// or a descendant finds its copy.
    pub(crate) fn map_recursive_clone_entities(&mut self) {
        let scope = core::mem::take(
            self.recursive_clone_scopes
                .last_mut()
                .expect("entity mapping runs inside a recursive clone scope"),
        );
        let map = |entity: Entity| scope.get(&entity).copied().unwrap_or(entity);
        for &cloned in scope.values() {
            let Some((archetype_id, row)) = self.entity_location(cloned) else {
                continue;
            };
            let table = self.archetypes.get(archetype_id);
            for &type_id in table.component_types() {
                let registration = self.archetypes.column_registration(type_id);
                if !registration.maps_entities() {
                    continue;
                }
                let Some(mut column) = table.get_owned_column_mut(type_id) else {
                    continue;
                };
                registration.map_entities(&mut column, row..row + 1, &map);
                drop(column);
                self.multi_instance_map.map_extras_entities(cloned, type_id, &map);
            }
        }
        *self
            .recursive_clone_scopes
            .last_mut()
            .expect("entity mapping runs inside a recursive clone scope") = scope;
    }

    // ------------------------------------------------------------------
    // Snapshot
    // ------------------------------------------------------------------

    /// Produce a deep clone of this `World` suitable for undo/redo and editor
    /// state capture.
    ///
    /// All archetype component data is deep-cloned via each column's cloner.
    /// This panics for any stored component type not declared copy: the
    /// snapshot copies the world verbatim, with no clone to skip, leave out
    /// or refuse a component.
    ///
    /// Resources are NOT cloned into the snapshot -- the snapshot receives a
    /// fresh empty `Resources`. This is intentional: resources often contain
    /// non-cloneable handles (GPU, script host, etc.) and should be
    /// re-populated by the caller if needed.
    ///
    /// Events are transient per-frame data, so the snapshot receives empty
    /// event queues.
    pub fn snapshot(&self) -> Self {
        for table in self.archetypes.tables() {
            for &type_id in table.component_types() {
                let info = self
                    .component_registry
                    .get(type_id)
                    .expect("archetype component must be registered");
                assert!(
                    info.clone_behavior == CloneBehavior::Copy,
                    "World::snapshot cannot copy component '{}': its clone behaviour is {:?}",
                    info.name,
                    info.clone_behavior
                );
            }
        }
        Self {
            entities: self.entities.clone(),
            free_list: self.free_list.clone(),
            alive_count: self.alive_count,
            next_index: AtomicU32::new(self.next_index.load(Ordering::Relaxed)),
            // The snapshot copies the entity table verbatim, so a release the
            // source has queued but not applied is equally unapplied here;
            // carrying it keeps both allocators in step.
            pending_reserved_releases: Mutex::new(self.pending_reserved_releases.lock().clone()),
            entity_ids: self.entity_ids.clone(),
            id_to_entity: self.id_to_entity.clone(),
            entity_ids_changed: self.entity_ids_changed,
            archetypes: self.archetypes.clone_deep(),
            component_registry: self.component_registry.clone(),
            resources: Resources::from_cursor(self.change_cursor()),
            events: Events::new(),
            on_add_hooks: IdMap::default(),
            on_remove_hooks: IdMap::default(),
            deferred_component_hooks: None,
            hook_depth: 0,
            transform_2d_changes: self.transform_2d_changes,
            transform_3d_changes: self.transform_3d_changes,
            delayed_destroys: Vec::new(),
            multi_instance_map: self.multi_instance_map.clone_deep(),
            // Observers are runtime wiring (like hooks), not entity data; a
            // snapshot starts with none and is re-wired by its owner if needed.
            despawn_observers: Vec::new(),
            despawn_in_progress: HashSet::new(),
            despawn_log: activity::DespawnLog::default(),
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

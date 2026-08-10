use super::*;

impl World {
    // ------------------------------------------------------------------
    // Private helpers
    // ------------------------------------------------------------------

    /// Move an entity between archetypes, optionally adding extra components.
    ///
    /// `extra_components`: a slice of (type_id, ptr) pairs for components
    /// being added that are NOT in the old archetype.
    ///
    /// # Safety
    ///
    /// Every pointer in `extra_components` must reference a live, fully
    /// initialized value of the registered `Send + Sync + 'static` representation for
    /// its type id, with valid registered layout and glue. Each pointer must
    /// remain valid for the call and must not alias storage that this move can
    /// relocate. For non-`Copy` added values, ownership transfers into the new
    /// archetype; sources must not be accessed or dropped after success or
    /// unwind and must not alias another owned value.
    pub(super) unsafe fn move_entity_to_archetype(
        &mut self,
        entity: Entity,
        old_archetype_id: ArchetypeId,
        old_row: u32,
        new_archetype_id: ArchetypeId,
        extra_components: &[(ComponentTypeId, *const u8)],
        added_cursor: Option<ChangeCursor>,
    ) {
        if old_row == u32::MAX {
            let added = added_cursor.expect("reserved components require an addition cursor");
            let change_data: SmallVec<[(ComponentTypeId, RowChange); 16]> = extra_components
                .iter()
                .map(|(type_id, _)| {
                    (
                        *type_id,
                        RowChange {
                            added,
                            changed: ChangeCursor::START,
                        },
                    )
                })
                .collect();
            let new_row = unsafe {
                // SAFETY: a reserved entity has no retained columns, so the
                // caller supplies every initialized value in the target row.
                self.archetypes
                    .push_row(new_archetype_id, entity, extra_components, &change_data)
            };
            let meta = &mut self.entities[entity.index() as usize];
            meta.archetype_id = new_archetype_id;
            meta.row = new_row as u32;
            self.bump_structural_epoch();
            return;
        }

        let (new_row, swapped) = unsafe {
            self.archetypes.transfer_row(
                old_archetype_id,
                old_row as usize,
                new_archetype_id,
                entity,
                extra_components,
                added_cursor,
            )
        };
        if let Some(moved_entity) = swapped {
            self.entities[moved_entity.index() as usize].row = old_row;
        }

        // Update entity metadata.
        let meta = &mut self.entities[entity.index() as usize];
        meta.archetype_id = new_archetype_id;
        meta.row = new_row as u32;

        // This is the sole funnel for component add/remove (both the typed and
        // by-id paths route here for the structural case; the in-place overwrite
        // paths return before reaching it). It moved the entity's bytes out of
        // the old column and into the new one, and the swap-remove also shifted
        // another entity's row -- both invalidate outstanding raw pointers.
        self.bump_structural_epoch();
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
    pub(super) fn resolve_requirements(
        &self,
        entity: Entity,
        primary_type_id: ComponentTypeId,
    ) -> Vec<ResolvedRequirement> {
        let meta = self.entities[entity.index() as usize];
        let current_types = self.archetypes.get(meta.archetype_id).component_types();
        let present: HashSet<ComponentTypeId> = current_types.iter().copied().collect();
        self.resolve_requirements_from_types(&present, primary_type_id)
    }

    /// Resolve requirements against a prospective component set. This lets a
    /// bundle account for requirements introduced by earlier tuple members
    /// without moving the entity through intermediate archetypes.
    pub(super) fn resolve_requirements_from_types(
        &self,
        present: &HashSet<ComponentTypeId>,
        primary_type_id: ComponentTypeId,
    ) -> Vec<ResolvedRequirement> {
        let mut visited = present.clone();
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
    pub(super) fn find_or_create_add_target(
        &mut self,
        base_archetype_id: ArchetypeId,
        new_type_ids: &[ComponentTypeId],
        cache_primary_edge: bool,
    ) -> ArchetypeId {
        let mut signature = new_type_ids.to_vec();
        signature.sort_unstable();
        signature.dedup();
        if cache_primary_edge {
            let primary = new_type_ids
                .first()
                .copied()
                .expect("component add must include at least one type");
            if let Some(target) = self.archetypes.find_add_target(base_archetype_id, primary) {
                return target;
            }
        } else if let Some(target) = self
            .archetypes
            .find_bundle_add_target(base_archetype_id, &signature)
        {
            return target;
        }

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
            .cache_bundle_add_edge(base_archetype_id, signature, target);

        // Cache add edge for the primary component (first in new_type_ids).
        if cache_primary_edge {
            let primary = new_type_ids
                .first()
                .copied()
                .expect("component add must include at least one type");
            self.archetypes
                .cache_add_edge(base_archetype_id, primary, target);
        }

        target
    }

    /// Check removal guards for a component being removed. Returns a list of
    /// component type ids that should be cascade-removed, or an error if
    /// removal is prevented.
    pub(super) fn check_removal_guards(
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

    pub(super) fn plan_component_batch_removal(
        &self,
        present_types: &[ComponentTypeId],
        requested_types: &[ComponentTypeId],
    ) -> Result<SmallVec<[ComponentTypeId; 16]>, &'static str> {
        let present: HashSet<ComponentTypeId> = present_types.iter().copied().collect();
        let mut requested: SmallVec<[ComponentTypeId; 16]> = requested_types
            .iter()
            .copied()
            .filter(|type_id| present.contains(type_id))
            .collect();
        requested.sort_unstable();
        requested.dedup();

        let mut removed: HashSet<ComponentTypeId> = requested.iter().copied().collect();
        let mut pending: VecDeque<ComponentTypeId> = requested.iter().copied().collect();
        while let Some(required_type) = pending.pop_front() {
            let mut dependents: SmallVec<[ComponentTypeId; 8]> = self
                .component_registry
                .required_by(required_type)
                .iter()
                .copied()
                .filter(|dependent| present.contains(dependent))
                .collect();
            dependents.sort_unstable();

            for dependent in dependents {
                if removed.contains(&dependent) {
                    continue;
                }
                let policy = self
                    .component_registry
                    .get(dependent)
                    .and_then(|info| {
                        info.required_components
                            .iter()
                            .find(|requirement| requirement.type_id == required_type)
                            .map(|requirement| requirement.removal_policy)
                    })
                    .unwrap_or(RemovalPolicy::Prevent);
                if policy == RemovalPolicy::Cascade {
                    removed.insert(dependent);
                    pending.push_back(dependent);
                }
            }
        }

        let mut warned_dependents = SmallVec::<[&'static str; 8]>::new();
        for &required_type in present_types {
            if !removed.contains(&required_type) {
                continue;
            }
            let mut dependents: SmallVec<[ComponentTypeId; 8]> = self
                .component_registry
                .required_by(required_type)
                .iter()
                .copied()
                .filter(|dependent| present.contains(dependent) && !removed.contains(dependent))
                .collect();
            dependents.sort_unstable();

            for dependent in dependents {
                let policy = self
                    .component_registry
                    .get(dependent)
                    .and_then(|info| {
                        info.required_components
                            .iter()
                            .find(|requirement| requirement.type_id == required_type)
                            .map(|requirement| requirement.removal_policy)
                    })
                    .unwrap_or(RemovalPolicy::Prevent);
                let dependent_name = self
                    .component_registry
                    .get(dependent)
                    .map_or("unknown", |info| info.name);
                match policy {
                    RemovalPolicy::Prevent => {
                        tracing::warn!("cannot remove component: required by {}", dependent_name);
                        return Err("cannot remove: required by dependent component");
                    }
                    RemovalPolicy::Warn => warned_dependents.push(dependent_name),
                    RemovalPolicy::Cascade => {}
                }
            }
        }

        for dependent_name in warned_dependents {
            tracing::warn!(
                "removing component required by {} (Warn policy)",
                dependent_name
            );
        }

        Ok(present_types
            .iter()
            .copied()
            .filter(|type_id| removed.contains(type_id))
            .collect())
    }

    pub(super) fn find_or_create_batch_remove_target(
        &mut self,
        source: ArchetypeId,
        removed_types: &[ComponentTypeId],
    ) -> ArchetypeId {
        if removed_types.len() == 1 {
            if let Some(target) = self.archetypes.find_remove_target(source, removed_types[0]) {
                return target;
            }
        } else if let Some(target) = self
            .archetypes
            .find_bundle_remove_target(source, removed_types)
        {
            return target;
        }

        let retained_types: SmallVec<[ComponentTypeId; 16]> = self
            .archetypes
            .get(source)
            .component_types()
            .iter()
            .copied()
            .filter(|type_id| !removed_types.contains(type_id))
            .collect();
        let infos: SmallVec<[(ComponentTypeId, ComponentInfo); 16]> = retained_types
            .iter()
            .map(|type_id| {
                let source = self
                    .component_registry
                    .get(*type_id)
                    .expect("registered component");
                (
                    *type_id,
                    ComponentInfo {
                        type_id: source.type_id,
                        layout: source.layout,
                        drop_fn: source.drop_fn,
                        clone_fn: source.clone_fn,
                        name: source.name,
                        byte_accessible: source.byte_accessible,
                        required_components: Vec::new(),
                    },
                )
            })
            .collect();
        let refs: SmallVec<[(ComponentTypeId, &ComponentInfo); 16]> = infos
            .iter()
            .map(|(type_id, info)| (*type_id, info))
            .collect();
        let target = self.archetypes.get_or_insert(&refs);
        if removed_types.len() == 1 {
            self.archetypes
                .cache_remove_edge(source, removed_types[0], target);
        } else {
            self.archetypes
                .cache_bundle_remove_edge(source, removed_types.to_vec(), target);
        }
        target
    }

    /// Fire on_add hooks for the given component types on an entity.
    pub(super) fn fire_on_add_hooks(&mut self, entity: Entity, type_ids: &[ComponentTypeId]) {
        let hooks: Vec<HookFn> = type_ids
            .iter()
            .flat_map(|tid| {
                self.on_add_hooks
                    .get(tid)
                    .into_iter()
                    .flat_map(|hooks| hooks.iter().map(|hook| Arc::clone(&hook.callback)))
            })
            .collect();
        self.queue_or_dispatch_component_hooks(entity, hooks);
    }

    /// Fire on_remove hooks for the given component types on an entity.
    pub(super) fn fire_on_remove_hooks(&mut self, entity: Entity, type_ids: &[ComponentTypeId]) {
        let hooks: Vec<HookFn> = type_ids
            .iter()
            .flat_map(|tid| {
                self.on_remove_hooks
                    .get(tid)
                    .into_iter()
                    .flat_map(|hooks| hooks.iter().map(|hook| Arc::clone(&hook.callback)))
            })
            .collect();

        self.queue_or_dispatch_component_hooks(entity, hooks);
    }

    fn queue_or_dispatch_component_hooks(&mut self, entity: Entity, callbacks: Vec<HookFn>) {
        if callbacks.is_empty() {
            return;
        }
        if let Some(deferred) = self.deferred_component_hooks.as_mut() {
            deferred.push_back(DeferredComponentHookBatch { entity, callbacks });
            return;
        }
        self.dispatch_component_hooks(entity, callbacks);
    }

    pub(super) fn dispatch_component_hooks(&mut self, entity: Entity, callbacks: Vec<HookFn>) {
        let prior_depth = self.hook_depth;
        assert!(prior_depth < 8, "component hook recursion limit exceeded");
        self.hook_depth = prior_depth + 1;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for callback in callbacks {
                callback(self, entity);
            }
        }));
        self.hook_depth = prior_depth;
        if let Err(payload) = result {
            std::panic::resume_unwind(payload);
        }
    }
}

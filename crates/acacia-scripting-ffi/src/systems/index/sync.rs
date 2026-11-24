use super::*;

impl ScriptDispatchIndex {
    pub(super) fn store_revisions(world: &World) -> ManagedScriptStoreRevisions {
        world
            .get_resource::<ManagedScriptStore>()
            .map(|store| store.revisions())
            .unwrap_or_default()
    }

    pub(super) fn observes_store(&self, world: &World) -> bool {
        self.observed_store_revisions == Self::store_revisions(world)
    }

    pub(super) fn observes_store_topology(&self, revisions: ManagedScriptStoreRevisions) -> bool {
        self.observed_store_revisions.instance() == revisions.instance()
            && self.observed_store_revisions.topology() == revisions.topology()
    }

    pub(super) fn rebuilt_after_store_change(self, world: &World) -> Self {
        let rebuild_count = self.rebuild_count.wrapping_add(1);
        let metadata_sync_count = self.metadata_sync_count;
        #[cfg(test)]
        let derived_rebuild_count = self.derived_rebuild_count.wrapping_add(1);
        let mut rebuilt = Self::rebuilt(world);
        rebuilt.rebuild_count = rebuild_count;
        rebuilt.metadata_sync_count = metadata_sync_count;
        #[cfg(test)]
        {
            rebuilt.derived_rebuild_count = derived_rebuild_count;
        }
        rebuilt
    }

    #[cfg(test)]
    pub(crate) fn observed_store_revisions(&self) -> ManagedScriptStoreRevisions {
        self.observed_store_revisions
    }

    pub(crate) fn accept_topology_change(
        &mut self,
        before: ManagedScriptStoreRevisions,
        after: ManagedScriptStoreRevisions,
    ) -> bool {
        if self.observed_store_revisions != before
            || before.instance() != after.instance()
            || before.dispatch_state() != after.dispatch_state()
            || before.topology() == after.topology()
        {
            return false;
        }
        self.observed_store_revisions = after;
        true
    }

    pub(crate) fn accept_attachment_change(
        &mut self,
        before: ManagedScriptStoreRevisions,
        after: ManagedScriptStoreRevisions,
    ) -> bool {
        let adopts_fresh_store = self.entries.is_empty()
            && self.observed_store_revisions == ManagedScriptStoreRevisions::default()
            && before.topology() == 0
            && before.dispatch_state() == 0;
        if (self.observed_store_revisions != before && !adopts_fresh_store)
            || before.instance() != after.instance()
            || before.topology() == after.topology()
        {
            return false;
        }
        self.observed_store_revisions = after;
        true
    }

    pub(crate) fn accept_state_change(
        &mut self,
        before: ManagedScriptStoreRevisions,
        after: ManagedScriptStoreRevisions,
    ) -> bool {
        if self.observed_store_revisions != before
            || before.instance() != after.instance()
            || before.topology() != after.topology()
        {
            return false;
        }
        self.observed_store_revisions = after;
        true
    }

    pub(super) fn synchronize_dispatch_state(&mut self, world: &World) {
        let revisions = Self::store_revisions(world);
        let Some(store) = world.get_resource::<ManagedScriptStore>() else {
            self.observed_store_revisions = revisions;
            return;
        };
        let mut phase_indexes_dirty = false;
        for dispatch in &mut self.entries {
            let Some(stored) = store.get(
                dispatch.script.key.entity,
                dispatch.script.key.script_type_id,
            ) else {
                continue;
            };
            if stored.attachment_identity() != dispatch.script.attachment_identity {
                continue;
            }
            let slot = stored.slot();
            phase_indexes_dirty |= dispatch.script.started != slot.started;
            dispatch.script.enabled =
                u8::from(acacia_scripting_core::managed_component::is_enabled(
                    world,
                    dispatch.script.key.entity,
                    dispatch.script.key.script_type_id,
                ));
            dispatch.script.started = slot.started;
        }
        self.phase_indexes_dirty |= phase_indexes_dirty;
        self.observed_store_revisions = revisions;
    }

    /// Reads the blob of every row that holds one again. Only a freed blob
    /// advances the generation, so the rows are read once per generation
    /// instead of once per dispatch.
    pub(super) fn refresh_fixed_blobs(&mut self, world: &World) {
        let generation = current_fixed_field_blob_generation();
        let store = world.get_resource::<ManagedScriptStore>();
        for dispatch in &mut self.entries {
            let script = &mut dispatch.script;
            if script.fixed_blob.len == 0 {
                continue;
            }
            script.fixed_blob = store
                .as_deref()
                .and_then(|store| store.get(script.key.entity, script.key.script_type_id))
                .filter(|stored| stored.attachment_identity() == script.attachment_identity)
                .map_or_else(DispatchFixedBlob::default, captured_fixed_blob);
        }
        self.fixed_blob_generation = generation;
    }

    pub(super) fn synchronize_metadata(&mut self, world: &World) {
        let type_map = world.resource::<ScriptTypeMap>();
        if self.observed_type_revision == type_map.dispatch_revision() {
            return;
        }
        let metadata: HashMap<ScriptTypeId, (i32, u32, u16)> = type_map
            .iter_script_types()
            .enumerate()
            .map(|(registration_index, &script_type_id)| {
                (
                    script_type_id,
                    (
                        type_map.execution_order(script_type_id),
                        registration_index as u32,
                        type_map
                            .callback_mask(script_type_id)
                            .unwrap_or(CallbackMask::ALL)
                            .0,
                    ),
                )
            })
            .collect();
        self.entries.retain_mut(|entry| {
            let script_type_id = ScriptTypeId(entry.script.script_type_id);
            let Some(&(execution_order, registration_index, callback_mask)) =
                metadata.get(&script_type_id)
            else {
                return false;
            };
            entry.script.callback_mask = callback_mask;
            entry.sort_key = DispatchSortKey {
                execution_order,
                registration_index,
                sequence: entry.sort_key.sequence,
            };
            true
        });
        let mut indexed = self
            .entries
            .iter()
            .map(|entry| entry.script.key)
            .collect::<HashSet<_>>();
        let missing = world
            .get_resource::<ManagedScriptStore>()
            .into_iter()
            .flat_map(|store| {
                store
                    .iter()
                    .map(|(entity, script_type_id, stored)| {
                        (
                            entity,
                            script_type_id,
                            stored.attachment_identity(),
                            stored.insertion_sequence(),
                            *stored.slot(),
                            captured_fixed_blob(stored),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .filter_map(
                |(
                    entity,
                    script_type_id,
                    attachment_identity,
                    insertion_sequence,
                    slot,
                    fixed_blob,
                )| {
                    let &(execution_order, registration_index, callback_mask) =
                        metadata.get(&script_type_id)?;
                    let key = DispatchIndexKey {
                        entity,
                        script_type_id,
                    };
                    if slot.gc_handle == 0 || !indexed.insert(key) {
                        return None;
                    }
                    let active_in_hierarchy = world.is_active_in_hierarchy(entity);
                    Some((
                        key,
                        attachment_identity,
                        insertion_sequence,
                        slot,
                        fixed_blob,
                        execution_order,
                        registration_index,
                        callback_mask,
                        active_in_hierarchy,
                    ))
                },
            )
            .collect::<Vec<_>>();
        for (
            key,
            attachment_identity,
            insertion_sequence,
            slot,
            fixed_blob,
            execution_order,
            registration_index,
            callback_mask,
            active_in_hierarchy,
        ) in missing
        {
            self.entries.push(DispatchEntry {
                sort_key: DispatchSortKey {
                    execution_order,
                    registration_index,
                    sequence: insertion_sequence,
                },
                script: IndexedScript {
                    key,
                    attachment_identity,
                    gc_handle: slot.gc_handle,
                    entity_bits: slot.entity_bits,
                    callback_mask,
                    enabled: u8::from(acacia_scripting_core::managed_component::is_enabled(
                        world,
                        key.entity,
                        key.script_type_id,
                    )),
                    started: slot.started,
                    script_type_id: key.script_type_id.0,
                    active_in_hierarchy,
                    phase_active_in_hierarchy: active_in_hierarchy,
                    fixed_blob,
                },
            });
        }
        self.order_dirty = true;
        self.phase_indexes_dirty = true;
        self.observed_type_revision = type_map.dispatch_revision();
        self.metadata_sync_count = self.metadata_sync_count.wrapping_add(1);
    }
}

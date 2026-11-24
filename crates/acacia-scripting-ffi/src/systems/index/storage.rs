use super::*;

impl ScriptDispatchIndex {
    pub fn empty(observed_type_revision: u64) -> Self {
        Self::empty_with_store_revisions(observed_type_revision, Default::default())
    }

    fn empty_with_store_revisions(
        observed_type_revision: u64,
        observed_store_revisions: ManagedScriptStoreRevisions,
    ) -> Self {
        Self {
            entries: Vec::new(),
            positions: HashMap::new(),
            by_entity: HashMap::new(),
            update_entries: Vec::new(),
            fixed_entries: Vec::new(),
            late_entries: Vec::new(),
            phase_activity_dirty: HashSet::new(),
            transition_activity_dirty: HashSet::new(),
            activity_changes: ChangeReader::from_start(),
            order_dirty: false,
            phase_indexes_dirty: false,
            observed_type_revision,
            observed_store_revisions,
            fixed_blob_generation: current_fixed_field_blob_generation(),
            rebuild_count: 0,
            metadata_sync_count: 0,
            #[cfg(test)]
            derived_rebuild_count: 0,
        }
    }

    pub(super) fn rebuilt(world: &World) -> Self {
        let Some(type_map) = world.get_resource::<ScriptTypeMap>() else {
            let mut index = Self::empty(0);
            index.rebuild_count = 1;
            return index;
        };
        let Some(store) = world.get_resource::<ManagedScriptStore>() else {
            let mut index = Self::empty(type_map.dispatch_revision());
            index.rebuild_count = 1;
            return index;
        };
        let mut index =
            Self::empty_with_store_revisions(type_map.dispatch_revision(), store.revisions());
        for (entity, script_type_id, stored) in store.iter() {
            let Some(registration_index) = type_map.dispatch_registration_index(script_type_id)
            else {
                continue;
            };
            let slot = stored.slot();
            if slot.gc_handle == 0 {
                continue;
            }
            let sort_key = DispatchSortKey {
                execution_order: type_map.execution_order(script_type_id),
                registration_index,
                sequence: stored.insertion_sequence(),
            };
            let key = DispatchIndexKey {
                entity,
                script_type_id,
            };
            let active_in_hierarchy = world.is_active_in_hierarchy(entity);
            index.entries.push(DispatchEntry {
                sort_key,
                script: IndexedScript {
                    key,
                    attachment_identity: stored.attachment_identity(),
                    gc_handle: slot.gc_handle,
                    entity_bits: slot.entity_bits,
                    callback_mask: type_map
                        .callback_mask(script_type_id)
                        .unwrap_or(CallbackMask::ALL)
                        .0,
                    enabled: u8::from(acacia_scripting_core::managed_component::is_enabled(
                        world,
                        entity,
                        script_type_id,
                    )),
                    started: slot.started,
                    script_type_id: script_type_id.0,
                    active_in_hierarchy,
                    phase_active_in_hierarchy: active_in_hierarchy,
                    fixed_blob: captured_fixed_blob(stored),
                },
            });
        }
        index.entries.sort_by_key(|entry| entry.sort_key);
        index.rebuild_derived_indexes();
        index.activity_changes = ChangeReader::from_cursor(world.change_cursor());
        index.rebuild_count = 1;
        index
    }

    fn insert_with_metadata(
        &mut self,
        key: DispatchIndexKey,
        attachment_identity: u64,
        slot: &ScriptSlot,
        sort_key: DispatchSortKey,
        enabled: bool,
        active_in_hierarchy: bool,
    ) -> &mut IndexedScript {
        let existing_position = self.positions.get(&key).copied();
        let replacement = DispatchEntry {
            sort_key,
            script: IndexedScript {
                key,
                attachment_identity,
                gc_handle: slot.gc_handle,
                entity_bits: slot.entity_bits,
                callback_mask: slot.callback_mask,
                enabled: u8::from(enabled),
                started: slot.started,
                script_type_id: key.script_type_id.0,
                active_in_hierarchy,
                phase_active_in_hierarchy: active_in_hierarchy,
                fixed_blob: DispatchFixedBlob::default(),
            },
        };
        let position = if let Some(position) = existing_position {
            self.order_dirty |= self.entries[position].sort_key != sort_key;
            self.entries[position] = replacement;
            position
        } else {
            let position = self.entries.len();
            self.entries.push(replacement);
            self.positions.insert(key, position);
            self.by_entity.entry(key.entity).or_default().push(key);
            self.order_dirty = true;
            position
        };
        self.phase_indexes_dirty = true;
        &mut self.entries[position].script
    }

    /// Indexes the attachment and returns its row, which carries no fixed-field
    /// blob until the caller sets one. A slot without a managed object removes
    /// the key instead.
    pub(crate) fn upsert(
        &mut self,
        attachment: DispatchAttachmentKey,
        insertion_sequence: u64,
        slot: &ScriptSlot,
        type_map: &ScriptTypeMap,
        enabled: bool,
        active_in_hierarchy: bool,
    ) -> Option<&mut IndexedScript> {
        let DispatchAttachmentKey {
            key,
            attachment_identity,
        } = attachment;
        if slot.gc_handle == 0 {
            self.remove(key);
            return None;
        }
        let registration_index = type_map
            .dispatch_registration_index(key.script_type_id)
            .unwrap_or(type_map.len() as u32);
        Some(self.insert_with_metadata(
            key,
            attachment_identity,
            slot,
            DispatchSortKey {
                execution_order: type_map.execution_order(key.script_type_id),
                registration_index,
                sequence: insertion_sequence,
            },
            enabled,
            active_in_hierarchy,
        ))
    }

    pub(crate) fn remove(&mut self, key: DispatchIndexKey) -> Option<IndexedScript> {
        let position = self.positions.remove(&key)?;
        let removed = self.entries.swap_remove(position).script;
        if let Some(moved) = self.entries.get(position) {
            self.positions.insert(moved.script.key, position);
        }
        if let Some(keys) = self.by_entity.get_mut(&key.entity) {
            if let Some(key_position) = keys.iter().position(|candidate| *candidate == key) {
                keys.swap_remove(key_position);
            }
            if keys.is_empty() {
                self.by_entity.remove(&key.entity);
            }
        }
        self.order_dirty = true;
        self.phase_indexes_dirty = true;
        if !self.by_entity.contains_key(&key.entity) {
            self.phase_activity_dirty.remove(&key.entity);
            self.transition_activity_dirty.remove(&key.entity);
        }
        Some(removed)
    }

    pub(crate) fn remove_entity(&mut self, entity: Entity) {
        let Some(keys) = self.by_entity.remove(&entity) else {
            return;
        };
        for key in keys {
            let Some(position) = self.positions.remove(&key) else {
                continue;
            };
            self.entries.swap_remove(position);
            if let Some(moved) = self.entries.get(position) {
                self.positions.insert(moved.script.key, position);
            }
        }
        self.phase_activity_dirty.remove(&entity);
        self.transition_activity_dirty.remove(&entity);
        self.order_dirty = true;
        self.phase_indexes_dirty = true;
    }

    pub(crate) fn set_enabled(&mut self, key: DispatchIndexKey, enabled: bool) {
        if let Some(position) = self.positions.get(&key).copied() {
            self.entries[position].script.enabled = u8::from(enabled);
        }
    }

    pub(crate) fn mark_started(&mut self, keys: &[DispatchAttachmentKey]) {
        let mut changed = false;
        for attachment in keys {
            if let Some(position) = self.positions.get(&attachment.key).copied() {
                let entry = &mut self.entries[position].script;
                if entry.attachment_identity != attachment.attachment_identity {
                    continue;
                }
                changed |= entry.started == 0;
                entry.started = 1;
            }
        }
        if changed {
            self.phase_indexes_dirty = true;
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn rebuild_count(&self) -> u64 {
        self.rebuild_count
    }

    pub fn metadata_sync_count(&self) -> u64 {
        self.metadata_sync_count
    }
}

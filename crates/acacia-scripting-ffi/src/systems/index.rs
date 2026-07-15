use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::ComponentHook;
use acacia_ecs::{ChangeReader, Disabled, DisabledByParent, Resource, World};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{ManagedScriptStore, ManagedScriptStoreRevisions};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct DispatchIndexKey {
    pub(crate) entity: Entity,
    pub(crate) script_type_id: ScriptTypeId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DispatchAttachmentKey {
    pub(crate) key: DispatchIndexKey,
    pub(crate) attachment_identity: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct DispatchSortKey {
    execution_order: i32,
    registration_index: u32,
    sequence: u64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct IndexedScript {
    pub(crate) key: DispatchIndexKey,
    pub(crate) attachment_identity: u64,
    pub(crate) gc_handle: u64,
    pub(crate) entity_bits: u64,
    pub(crate) callback_mask: u8,
    pub(crate) enabled: u8,
    pub(crate) started: u8,
    pub(crate) script_type_id: u64,
    pub(crate) active_in_hierarchy: bool,
    pub(crate) phase_active_in_hierarchy: bool,
}

#[derive(Clone, Copy, Debug)]
struct DispatchEntry {
    sort_key: DispatchSortKey,
    script: IndexedScript,
}

pub struct ScriptDispatchIndex {
    entries: Vec<DispatchEntry>,
    positions: HashMap<DispatchIndexKey, usize>,
    by_entity: HashMap<Entity, Vec<DispatchIndexKey>>,
    update_entries: Vec<usize>,
    fixed_entries: Vec<usize>,
    late_entries: Vec<usize>,
    phase_activity_dirty: HashSet<Entity>,
    transition_activity_dirty: HashSet<Entity>,
    activity_changes: ChangeReader,
    order_dirty: bool,
    phase_indexes_dirty: bool,
    observed_type_revision: u64,
    observed_store_revisions: ManagedScriptStoreRevisions,
    rebuild_count: u64,
    metadata_sync_count: u64,
    #[cfg(test)]
    derived_rebuild_count: u64,
}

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
            rebuild_count: 0,
            metadata_sync_count: 0,
            #[cfg(test)]
            derived_rebuild_count: 0,
        }
    }

    fn rebuilt(world: &World) -> Self {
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
            let execution_order = type_map.execution_order(script_type_id);
            let sort_key = DispatchSortKey {
                execution_order,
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
                    enabled: slot.enabled,
                    started: slot.started,
                    script_type_id: script_type_id.0,
                    active_in_hierarchy,
                    phase_active_in_hierarchy: active_in_hierarchy,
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
        script_type_id: ScriptTypeId,
        attachment_identity: u64,
        insertion_sequence: u64,
        slot: &ScriptSlot,
        execution_order: i32,
        registration_index: u32,
        active_in_hierarchy: bool,
    ) {
        let existing_position = self.positions.get(&key).copied();
        let sort_key = DispatchSortKey {
            execution_order,
            registration_index,
            sequence: insertion_sequence,
        };
        let indexed = IndexedScript {
            key,
            attachment_identity,
            gc_handle: slot.gc_handle,
            entity_bits: slot.entity_bits,
            callback_mask: slot.callback_mask,
            enabled: slot.enabled,
            started: slot.started,
            script_type_id: script_type_id.0,
            active_in_hierarchy,
            phase_active_in_hierarchy: active_in_hierarchy,
        };
        let replacement = DispatchEntry {
            sort_key,
            script: indexed,
        };
        if let Some(position) = existing_position {
            self.order_dirty |= self.entries[position].sort_key != sort_key;
            self.entries[position] = replacement;
        } else {
            let position = self.entries.len();
            self.entries.push(replacement);
            self.positions.insert(key, position);
            self.by_entity.entry(key.entity).or_default().push(key);
            self.order_dirty = true;
        }
        self.phase_indexes_dirty = true;
    }

    pub(crate) fn upsert(
        &mut self,
        entity: Entity,
        script_type_id: ScriptTypeId,
        attachment_identity: u64,
        insertion_sequence: u64,
        slot: &ScriptSlot,
        type_map: &ScriptTypeMap,
        active_in_hierarchy: bool,
    ) {
        if slot.gc_handle == 0 {
            self.remove(DispatchIndexKey {
                entity,
                script_type_id,
            });
            return;
        }
        let registration_index = type_map
            .dispatch_registration_index(script_type_id)
            .unwrap_or(type_map.len() as u32);
        self.insert_with_metadata(
            DispatchIndexKey {
                entity,
                script_type_id,
            },
            script_type_id,
            attachment_identity,
            insertion_sequence,
            slot,
            type_map.execution_order(script_type_id),
            registration_index,
            active_in_hierarchy,
        );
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

    #[cfg(test)]
    pub(crate) fn ordered(&self) -> impl Iterator<Item = &IndexedScript> {
        debug_assert!(!self.order_dirty);
        self.entries.iter().map(|entry| &entry.script)
    }

    pub(crate) fn update_phase(&self) -> impl Iterator<Item = &IndexedScript> {
        debug_assert!(!self.order_dirty && !self.phase_indexes_dirty);
        self.update_entries
            .iter()
            .map(|&position| &self.entries[position].script)
    }

    pub(crate) fn tick_phase(&self, mask_bit: u8) -> impl Iterator<Item = &IndexedScript> {
        debug_assert!(!self.order_dirty && !self.phase_indexes_dirty);
        let positions = match mask_bit {
            CallbackMask::CB_FIXED => &self.fixed_entries,
            CallbackMask::CB_LATE => &self.late_entries,
            _ => panic!("unsupported indexed script tick phase mask {mask_bit}"),
        };
        positions
            .iter()
            .map(|&position| &self.entries[position].script)
    }

    fn rebuild_derived_indexes(&mut self) {
        self.positions.clear();
        self.by_entity.clear();
        for (position, entry) in self.entries.iter().enumerate() {
            self.positions.insert(entry.script.key, position);
            self.by_entity
                .entry(entry.script.key.entity)
                .or_default()
                .push(entry.script.key);
        }
        self.phase_activity_dirty
            .retain(|entity| self.by_entity.contains_key(entity));
        self.transition_activity_dirty
            .retain(|entity| self.by_entity.contains_key(entity));
        self.rebuild_phase_indexes();
        self.order_dirty = false;
        #[cfg(test)]
        {
            self.derived_rebuild_count = self.derived_rebuild_count.wrapping_add(1);
        }
    }

    fn prepare_dispatch(&mut self) {
        if self.order_dirty {
            self.entries.sort_by_key(|entry| entry.sort_key);
            self.rebuild_derived_indexes();
        } else if self.phase_indexes_dirty {
            self.rebuild_phase_indexes();
        }
    }

    fn rebuild_phase_indexes(&mut self) {
        self.update_entries.clear();
        self.fixed_entries.clear();
        self.late_entries.clear();
        for (position, entry) in self.entries.iter().enumerate() {
            let script = &entry.script;
            let mask = CallbackMask(script.callback_mask);
            if script.started == 0 || mask.has(CallbackMask::CB_UPDATE) {
                self.update_entries.push(position);
            }
            if mask.has(CallbackMask::CB_FIXED) {
                self.fixed_entries.push(position);
            }
            if mask.has(CallbackMask::CB_LATE) {
                self.late_entries.push(position);
            }
        }
        self.phase_indexes_dirty = false;
    }

    fn mark_activity_dirty(&mut self, entity: Entity) {
        if self.by_entity.contains_key(&entity) {
            self.phase_activity_dirty.insert(entity);
            self.transition_activity_dirty.insert(entity);
        }
    }

    pub(crate) fn capture_activity_changes(&mut self, world: &World) {
        let read = world.change_read(&self.activity_changes);
        let changed = world
            .iter_component_changes_by_id(ComponentTypeId::of::<DisabledByParent>(), read)
            .map(|change| change.entity)
            .filter(|entity| self.by_entity.contains_key(entity))
            .collect::<Vec<_>>();
        for entity in changed {
            self.mark_activity_dirty(entity);
        }
        self.activity_changes.commit(read);
    }

    fn refresh_phase_activity(&mut self, world: &World) {
        let dirty = std::mem::take(&mut self.phase_activity_dirty);
        for entity in dirty {
            if !world.is_alive(entity) {
                self.remove_entity(entity);
                continue;
            }
            let active = world.is_active_in_hierarchy(entity);
            let Some(keys) = self.by_entity.get(&entity) else {
                continue;
            };
            for key in keys {
                if let Some(position) = self.positions.get(key).copied() {
                    self.entries[position].script.phase_active_in_hierarchy = active;
                }
            }
        }
    }

    pub(crate) fn collect_active_transitions(
        &mut self,
        world: &World,
        transitions: &mut Vec<(DispatchAttachmentKey, u64, u64, u64, u8, bool)>,
    ) {
        let dirty = std::mem::take(&mut self.transition_activity_dirty);
        let mut live = Vec::with_capacity(dirty.len());
        let mut dead = Vec::new();
        for entity in dirty {
            self.phase_activity_dirty.remove(&entity);
            if !world.is_alive(entity) {
                dead.push(entity);
                continue;
            }
            live.push((entity, world.is_active_in_hierarchy(entity)));
        }
        for entity in dead {
            self.remove_entity(entity);
        }
        self.prepare_dispatch();

        let mut changed = Vec::new();
        for (entity, active) in live {
            let Some(keys) = self.by_entity.get(&entity) else {
                continue;
            };
            for key in keys {
                let Some(position) = self.positions.get(key).copied() else {
                    continue;
                };
                changed.push((position, active));
            }
        }
        changed.sort_unstable_by_key(|&(position, _)| position);
        for (position, active) in changed {
            let entry = &mut self.entries[position].script;
            if active != entry.active_in_hierarchy && entry.enabled != 0 {
                transitions.push((
                    DispatchAttachmentKey {
                        key: entry.key,
                        attachment_identity: entry.attachment_identity,
                    },
                    entry.gc_handle,
                    entry.entity_bits,
                    entry.script_type_id,
                    entry.callback_mask,
                    active,
                ));
            }
            entry.active_in_hierarchy = active;
            entry.phase_active_in_hierarchy = active;
        }
    }

    pub(crate) fn handles_for_entity(
        &self,
        store: &ManagedScriptStore,
        entity: Entity,
        enabled_only: bool,
    ) -> Option<Vec<u64>> {
        let keys = self.by_entity.get(&entity)?;
        let mut handles = keys
            .iter()
            .filter_map(|key| self.positions.get(key).copied())
            .filter_map(|position| {
                let dispatch = &self.entries[position];
                let entry = &dispatch.script;
                let slot = store
                    .get(entry.key.entity, entry.key.script_type_id)?
                    .slot();
                if slot.gc_handle == 0
                    || slot.entity_bits != entry.entity_bits
                    || (enabled_only && !slot.is_enabled())
                {
                    return None;
                }
                Some((dispatch.sort_key, slot.gc_handle))
            })
            .collect::<Vec<_>>();
        handles.sort_unstable_by_key(|(sort_key, _)| *sort_key);
        Some(handles.into_iter().map(|(_, handle)| handle).collect())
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

impl Resource for ScriptDispatchIndex {}

mod runtime;
mod sync;

#[cfg(test)]
pub(super) use runtime::hook_installation_count;
pub(super) use runtime::{ensure_dispatch_index, refresh_indexed_phase_activity};
pub(crate) use runtime::{
    index_attached_script, indexed_handles_for_entity, remove_indexed_entity,
    remove_indexed_script, set_indexed_enabled,
};

#[cfg(test)]
mod revision_tests;
#[cfg(test)]
mod tests;

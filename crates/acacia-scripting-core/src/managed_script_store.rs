use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ecs::id_map::IdMap;
use acacia_ecs::resource::Resource;

use crate::script_host::ScriptTypeId;
use crate::script_slot::ScriptSlot;
use acacia_script_fields::dynamic_script_fields::DynamicScriptFields;
use acacia_script_fields::fixed_field_arena::{
    FIXED_ARENA_MAX_PAGES, FIXED_ARENA_PAGE_BYTES, FIXED_ARENA_SLOT_HEADER_BYTES, FIXED_ARENA_WORD_BYTES,
    FixedBlobSlot, FixedFieldAllocation,
};

const _: () = {
    assert!(FIXED_ARENA_PAGE_BYTES == crate::script_packet::FIXED_ARENA_PAGE_BYTES);
    assert!(FIXED_ARENA_MAX_PAGES == crate::script_packet::FIXED_ARENA_MAX_PAGES);
    assert!(FIXED_ARENA_WORD_BYTES == crate::script_packet::FIXED_ARENA_WORD_BYTES);
    assert!(FIXED_ARENA_SLOT_HEADER_BYTES == crate::script_packet::FIXED_ARENA_SLOT_HEADER_BYTES);
};

#[derive(Clone, Debug)]
pub struct ManagedScriptEntry {
    slot: ScriptSlot,
    fixed_fields: FixedFieldAllocation,
    lifecycle_active: bool,
    attachment_identity: u64,
    attachment_lineage: u64,
    insertion_sequence: u64,
}

impl ManagedScriptEntry {
    pub fn new(slot: ScriptSlot, fixed_fields: Vec<u8>) -> Self {
        Self {
            slot,
            fixed_fields: FixedFieldAllocation::new(fixed_fields),
            lifecycle_active: false,
            attachment_identity: 0,
            attachment_lineage: 0,
            insertion_sequence: 0,
        }
    }

    pub fn slot(&self) -> &ScriptSlot {
        &self.slot
    }

    fn mark_started(&mut self) {
        self.slot.started = 1;
    }

    pub fn is_lifecycle_active(&self) -> bool {
        self.lifecycle_active
    }

    fn set_lifecycle_active(&mut self, active: bool) -> bool {
        let previous = self.lifecycle_active;
        self.lifecycle_active = active;
        previous
    }

    pub fn fixed_fields(&self) -> &[u8] {
        self.fixed_fields.as_slice()
    }

    pub fn fixed_fields_mut(&mut self) -> &mut [u8] {
        self.fixed_fields.as_mut_slice()
    }

    /// Arena slot coordinates managed hosts use to read and write these fixed
    /// fields while the attachment stays alive.
    pub fn fixed_fields_slot(&self) -> FixedBlobSlot {
        self.fixed_fields.slot()
    }

    pub fn attachment_identity(&self) -> u64 {
        self.attachment_identity
    }

    pub fn insertion_sequence(&self) -> u64 {
        self.insertion_sequence
    }
}

impl From<FixedBlobSlot> for crate::script_packet::DispatchFixedBlob {
    fn from(slot: FixedBlobSlot) -> Self {
        Self {
            page: slot.page,
            word_offset: slot.word_offset,
            len: slot.len,
            generation: slot.generation,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct ManagedEntityScripts {
    entries: IdMap<ScriptTypeId, ManagedScriptEntry>,
    insertion_order: Vec<Option<ScriptTypeId>>,
    insertion_positions: IdMap<ScriptTypeId, usize>,
    insertion_tombstones: usize,
    dynamic_fields: DynamicScriptFields,
}

impl ManagedEntityScripts {
    fn push_order(&mut self, script_type_id: ScriptTypeId) {
        let position = self.insertion_order.len();
        self.insertion_order.push(Some(script_type_id));
        let previous = self.insertion_positions.insert(script_type_id, position);
        debug_assert!(previous.is_none());
    }

    fn remove_order(&mut self, script_type_id: ScriptTypeId) {
        let Some(position) = self.insertion_positions.remove(&script_type_id) else {
            debug_assert!(false, "managed script order lost an attached type");
            return;
        };
        if self.insertion_order[position].take().is_some() {
            self.insertion_tombstones += 1;
        }
        self.compact_order_if_needed();
    }

    fn compact_order_if_needed(&mut self) {
        let live = self.insertion_positions.len();
        if live == 0 {
            self.insertion_order.clear();
            self.insertion_tombstones = 0;
            return;
        }
        if self.insertion_tombstones < live {
            return;
        }
        self.insertion_order.retain(Option::is_some);
        self.insertion_positions.clear();
        for (position, script_type_id) in self.insertion_order.iter().copied().enumerate() {
            self.insertion_positions.insert(
                script_type_id.expect("compacted order contains only live types"),
                position,
            );
        }
        self.insertion_tombstones = 0;
    }
}

type ManagedScriptKey = (Entity, ScriptTypeId);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManagedScriptStoreError {
    AlreadyAttached,
    ZeroHandle,
    FixedFieldSizeMismatch { expected: usize, actual: usize },
}

#[derive(Clone, Debug)]
pub struct ManagedScriptStore {
    entities: IdMap<Entity, ManagedEntityScripts>,
    insertion_order: Vec<Option<ManagedScriptKey>>,
    insertion_positions: IdMap<ManagedScriptKey, usize>,
    insertion_tombstones: usize,
    len: usize,
    revisions: ManagedScriptStoreRevisions,
    next_attachment_identity: u64,
    next_insertion_sequence: u64,
}

#[derive(Debug)]
pub struct ClonedManagedScript {
    pub script_type_id: ScriptTypeId,
    pub fixed_fields: Vec<u8>,
}

impl ManagedScriptStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn push_global_order(&mut self, key: ManagedScriptKey) {
        let position = self.insertion_order.len();
        self.insertion_order.push(Some(key));
        let previous = self.insertion_positions.insert(key, position);
        debug_assert!(previous.is_none());
    }

    fn take_attachment_identity(&mut self) -> u64 {
        self.next_attachment_identity = self.next_attachment_identity.wrapping_add(1);
        if self.next_attachment_identity == 0 {
            self.next_attachment_identity = 1;
        }
        self.next_attachment_identity
    }

    fn take_insertion_sequence(&mut self) -> u64 {
        self.next_insertion_sequence = self.next_insertion_sequence.wrapping_add(1);
        if self.next_insertion_sequence == 0 {
            self.next_insertion_sequence = 1;
        }
        self.next_insertion_sequence
    }

    fn mark_global_order_removed(&mut self, key: ManagedScriptKey) {
        let Some(position) = self.insertion_positions.remove(&key) else {
            debug_assert!(false, "managed script order lost an attached entry");
            return;
        };
        if self.insertion_order[position].take().is_some() {
            self.insertion_tombstones += 1;
        }
    }

    fn compact_global_order_if_needed(&mut self) {
        let live = self.insertion_positions.len();
        if live == 0 {
            self.insertion_order.clear();
            self.insertion_tombstones = 0;
            return;
        }
        if self.insertion_tombstones < live {
            return;
        }
        self.insertion_order.retain(Option::is_some);
        self.insertion_positions.clear();
        for (position, key) in self.insertion_order.iter().copied().enumerate() {
            self.insertion_positions
                .insert(key.expect("compacted order contains only live scripts"), position);
        }
        self.insertion_tombstones = 0;
    }

    pub fn insert(
        &mut self,
        entity: Entity,
        script_type_id: ScriptTypeId,
        mut entry: ManagedScriptEntry,
        expected_fixed_size: usize,
    ) -> Result<(), ManagedScriptStoreError> {
        if entry.fixed_fields.len() != expected_fixed_size {
            return Err(ManagedScriptStoreError::FixedFieldSizeMismatch {
                expected: expected_fixed_size,
                actual: entry.fixed_fields.len(),
            });
        }
        if self.contains(entity, script_type_id) {
            return Err(ManagedScriptStoreError::AlreadyAttached);
        }
        let attachment_lineage = self.take_attachment_identity();
        entry.insertion_sequence = self.take_insertion_sequence();
        entry.attachment_identity = if entry.slot.gc_handle == 0 {
            0
        } else {
            attachment_lineage
        };
        entry.attachment_lineage = attachment_lineage;
        let scripts = self.entities.entry(entity).or_default();
        scripts.push_order(script_type_id);
        scripts.entries.insert(script_type_id, entry);
        self.push_global_order((entity, script_type_id));
        self.len += 1;
        self.bump_topology_revision();
        Ok(())
    }

    pub fn adopt_neutralized(
        &mut self,
        entity: Entity,
        script_type_id: ScriptTypeId,
        slot: ScriptSlot,
        expected_fixed_size: usize,
    ) -> Result<bool, ManagedScriptStoreError> {
        if slot.gc_handle == 0 {
            return Err(ManagedScriptStoreError::ZeroHandle);
        }
        let Some(entry) = self.get(entity, script_type_id) else {
            return Ok(false);
        };
        if entry.fixed_fields.len() != expected_fixed_size {
            return Err(ManagedScriptStoreError::FixedFieldSizeMismatch {
                expected: expected_fixed_size,
                actual: entry.fixed_fields.len(),
            });
        }
        if entry.slot.gc_handle != 0 {
            return Err(ManagedScriptStoreError::AlreadyAttached);
        }
        let attachment_identity = self.take_attachment_identity();
        let entry = self
            .get_mut(entity, script_type_id)
            .expect("neutralized entry was checked above");
        entry.slot = slot;
        entry.lifecycle_active = false;
        entry.attachment_identity = attachment_identity;
        entry.attachment_lineage = attachment_identity;
        self.bump_topology_revision();
        Ok(true)
    }

    pub fn neutralize(&mut self, entity: Entity, script_type_id: ScriptTypeId) -> Option<ScriptSlot> {
        let entry = self.get_mut(entity, script_type_id)?;
        let previous = entry.slot;
        entry.slot = previous.neutralized_clone();
        entry.lifecycle_active = false;
        entry.attachment_identity = 0;
        self.bump_topology_revision();
        Some(previous)
    }

    pub fn contains(&self, entity: Entity, script_type_id: ScriptTypeId) -> bool {
        self.entities
            .get(&entity)
            .is_some_and(|scripts| scripts.entries.contains_key(&script_type_id))
    }

    pub fn get(&self, entity: Entity, script_type_id: ScriptTypeId) -> Option<&ManagedScriptEntry> {
        self.entities.get(&entity)?.entries.get(&script_type_id)
    }

    fn get_mut(&mut self, entity: Entity, script_type_id: ScriptTypeId) -> Option<&mut ManagedScriptEntry> {
        self.entities.get_mut(&entity)?.entries.get_mut(&script_type_id)
    }

    pub fn fixed_fields_mut(&mut self, entity: Entity, script_type_id: ScriptTypeId) -> Option<&mut [u8]> {
        Some(self.get_mut(entity, script_type_id)?.fixed_fields_mut())
    }

    pub fn set_lifecycle_active(&mut self, entity: Entity, script_type_id: ScriptTypeId, active: bool) -> Option<bool> {
        Some(self.get_mut(entity, script_type_id)?.set_lifecycle_active(active))
    }

    pub fn mark_started(&mut self, entity: Entity, script_type_id: ScriptTypeId, attachment_identity: u64) -> bool {
        let changed = {
            let Some(entry) = self.get_mut(entity, script_type_id) else {
                return false;
            };
            if entry.attachment_identity != attachment_identity || entry.slot.is_started() {
                return false;
            }
            entry.mark_started();
            true
        };
        if changed {
            self.bump_dispatch_state_revision();
        }
        changed
    }

    pub fn remove(&mut self, entity: Entity, script_type_id: ScriptTypeId) -> Option<ManagedScriptEntry> {
        let (entry, remove_entity) = {
            let scripts = self.entities.get_mut(&entity)?;
            let entry = scripts.entries.remove(&script_type_id)?;
            scripts.remove_order(script_type_id);
            scripts.dynamic_fields.remove_script(script_type_id.value());
            (entry, scripts.entries.is_empty())
        };
        if remove_entity {
            self.entities.remove(&entity);
        }
        self.mark_global_order_removed((entity, script_type_id));
        self.len -= 1;
        self.compact_global_order_if_needed();
        self.bump_topology_revision();
        Some(entry)
    }

    pub fn remove_entity(&mut self, entity: Entity) -> Vec<(ScriptTypeId, ManagedScriptEntry)> {
        let Some(scripts) = self.entities.remove(&entity) else {
            return Vec::new();
        };
        let ManagedEntityScripts {
            mut entries,
            insertion_order,
            ..
        } = scripts;
        let mut removed = Vec::with_capacity(entries.len());
        for script_type_id in insertion_order.into_iter().flatten() {
            if let Some(entry) = entries.remove(&script_type_id) {
                self.mark_global_order_removed((entity, script_type_id));
                removed.push((script_type_id, entry));
            }
        }
        debug_assert!(entries.is_empty());
        if !entries.is_empty() {
            let mut unordered = entries.into_iter().collect::<Vec<_>>();
            unordered.sort_unstable_by_key(|(script_type_id, _)| script_type_id.value());
            for (script_type_id, entry) in unordered {
                self.mark_global_order_removed((entity, script_type_id));
                removed.push((script_type_id, entry));
            }
        }
        self.len -= removed.len();
        self.compact_global_order_if_needed();
        self.bump_topology_revision();
        removed
    }

    pub fn clone_entity_storage(&mut self, source: Entity, cloned: Entity) -> Vec<ClonedManagedScript> {
        let Some(source_scripts) = self.entities.get(&source) else {
            return Vec::new();
        };
        let cloned_bits = (u64::from(cloned.generation()) << 32) | u64::from(cloned.index());
        let dynamic_fields = source_scripts.dynamic_fields.clone();
        let values = source_scripts
            .insertion_order
            .iter()
            .filter_map(|script_type_id| *script_type_id)
            .filter_map(|script_type_id| {
                let source = source_scripts.entries.get(&script_type_id)?;
                let mut slot = source.slot.neutralized_clone();
                slot.entity_bits = cloned_bits;
                Some((
                    script_type_id,
                    ManagedScriptEntry::new(slot, source.fixed_fields().to_vec()),
                ))
            })
            .collect::<Vec<_>>();
        if values.is_empty() {
            return Vec::new();
        }

        let mut scripts = ManagedEntityScripts {
            entries: IdMap::with_capacity_and_hasher(values.len(), Default::default()),
            insertion_order: Vec::with_capacity(values.len()),
            insertion_positions: IdMap::with_capacity_and_hasher(values.len(), Default::default()),
            insertion_tombstones: 0,
            dynamic_fields,
        };
        let mut cloned_scripts = Vec::with_capacity(values.len());
        for (script_type_id, mut entry) in values {
            entry.attachment_lineage = self.take_attachment_identity();
            entry.insertion_sequence = self.take_insertion_sequence();
            cloned_scripts.push(ClonedManagedScript {
                script_type_id,
                fixed_fields: entry.fixed_fields().to_vec(),
            });
            scripts.push_order(script_type_id);
            scripts.entries.insert(script_type_id, entry);
        }
        if let Some(replaced) = self.entities.insert(cloned, scripts) {
            let replaced_len = replaced.entries.len();
            for script_type_id in replaced.insertion_order.into_iter().flatten() {
                self.mark_global_order_removed((cloned, script_type_id));
            }
            self.len -= replaced_len;
            self.compact_global_order_if_needed();
        }
        for script in &cloned_scripts {
            self.push_global_order((cloned, script.script_type_id));
        }
        self.len += cloned_scripts.len();
        self.bump_topology_revision();
        cloned_scripts
    }

    pub fn iter(&self) -> impl Iterator<Item = (Entity, ScriptTypeId, &ManagedScriptEntry)> {
        self.insertion_order
            .iter()
            .filter_map(|key| *key)
            .filter_map(|(entity, type_id)| {
                self.entities
                    .get(&entity)?
                    .entries
                    .get(&type_id)
                    .map(|entry| (entity, type_id, entry))
            })
    }

    pub fn scripts_for_entity(&self, entity: Entity) -> impl Iterator<Item = (ScriptTypeId, &ManagedScriptEntry)> {
        self.entities.get(&entity).into_iter().flat_map(|scripts| {
            scripts
                .insertion_order
                .iter()
                .filter_map(|type_id| *type_id)
                .filter_map(move |type_id| scripts.entries.get(&type_id).map(|entry| (type_id, entry)))
        })
    }

    pub fn dynamic_fields(&self, entity: Entity) -> Option<&DynamicScriptFields> {
        Some(&self.entities.get(&entity)?.dynamic_fields)
    }

    pub fn dynamic_fields_mut(&mut self, entity: Entity) -> Option<&mut DynamicScriptFields> {
        Some(&mut self.entities.get_mut(&entity)?.dynamic_fields)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn reconcile_reload_snapshot(&mut self, snapshot: &Self) {
        let revisions = self.revisions;
        let next_attachment_identity = self.next_attachment_identity.max(snapshot.next_attachment_identity);
        let next_insertion_sequence = self.next_insertion_sequence.max(snapshot.next_insertion_sequence);
        let mut reconciled = snapshot.clone();
        let keys = reconciled
            .iter()
            .map(|(entity, script_type_id, _)| (entity, script_type_id))
            .collect::<Vec<_>>();

        for (entity, script_type_id) in keys {
            let expected_lineage = reconciled
                .get(entity, script_type_id)
                .expect("reload snapshot key is present")
                .attachment_lineage;
            let current = self
                .get(entity, script_type_id)
                .filter(|entry| entry.attachment_lineage == expected_lineage)
                .cloned();
            let current_dynamic = current.as_ref().and_then(|_| {
                self.dynamic_fields(entity)
                    .map(|fields| fields.clone_script(script_type_id.value()))
            });
            let replacement = current.unwrap_or_else(|| {
                reconciled
                    .get(entity, script_type_id)
                    .expect("reload snapshot key is present")
                    .clone()
            });
            let entry = reconciled
                .get_mut(entity, script_type_id)
                .expect("reload snapshot key is present");
            *entry = replacement;
            entry.slot = entry.slot.neutralized_clone();
            entry.lifecycle_active = false;
            entry.attachment_identity = 0;
            if let Some(dynamic) = current_dynamic {
                reconciled
                    .dynamic_fields_mut(entity)
                    .expect("reload snapshot entity owns dynamic storage")
                    .replace_script_from(script_type_id.value(), dynamic);
            }
        }

        reconciled.next_attachment_identity = next_attachment_identity;
        reconciled.next_insertion_sequence = next_insertion_sequence;
        reconciled.revisions = revisions;
        reconciled.bump_topology_revision();
        *self = reconciled;
    }
}

impl Resource for ManagedScriptStore {}

mod revisions;
pub use revisions::ManagedScriptStoreRevisions;

#[cfg(test)]
#[path = "tests/managed_script_store/mod.rs"]
mod tests;

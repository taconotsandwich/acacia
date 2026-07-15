use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::resource::Resource;

use crate::dynamic_script_fields::DynamicScriptFields;
use crate::script_host::ScriptTypeId;
use crate::script_slot::ScriptSlot;

#[derive(Clone, Debug)]
pub struct ManagedScriptEntry {
    slot: ScriptSlot,
    fixed_fields: Vec<u8>,
    lifecycle_active: bool,
    attachment_identity: u64,
    attachment_lineage: u64,
    insertion_sequence: u64,
}

impl ManagedScriptEntry {
    pub fn new(slot: ScriptSlot, fixed_fields: Vec<u8>) -> Self {
        let lifecycle_active = slot.is_enabled();
        Self {
            slot,
            fixed_fields,
            lifecycle_active,
            attachment_identity: 0,
            attachment_lineage: 0,
            insertion_sequence: 0,
        }
    }

    pub fn slot(&self) -> &ScriptSlot {
        &self.slot
    }

    pub fn set_enabled(&mut self, enabled: bool) -> bool {
        let previous = self.slot.is_enabled();
        self.slot.enabled = u8::from(enabled);
        previous
    }

    pub fn mark_started(&mut self) {
        self.slot.started = 1;
    }

    pub fn is_lifecycle_active(&self) -> bool {
        self.lifecycle_active
    }

    pub fn set_lifecycle_active(&mut self, active: bool) -> bool {
        let previous = self.lifecycle_active;
        self.lifecycle_active = active;
        previous
    }

    pub fn fixed_fields(&self) -> &[u8] {
        &self.fixed_fields
    }

    pub fn fixed_fields_mut(&mut self) -> &mut [u8] {
        &mut self.fixed_fields
    }

    pub fn attachment_identity(&self) -> u64 {
        self.attachment_identity
    }

    pub fn insertion_sequence(&self) -> u64 {
        self.insertion_sequence
    }
}

#[derive(Clone, Debug, Default)]
struct ManagedEntityScripts {
    entries: HashMap<ScriptTypeId, ManagedScriptEntry>,
    insertion_order: Vec<Option<ScriptTypeId>>,
    insertion_positions: HashMap<ScriptTypeId, usize>,
    insertion_tombstones: usize,
    dynamic_fields: DynamicScriptFields,
}

impl ManagedEntityScripts {
    fn push_order(&mut self, script_type_id: ScriptTypeId) {
        let position = self.insertion_order.len();
        self.insertion_order.push(Some(script_type_id));
        debug_assert!(self
            .insertion_positions
            .insert(script_type_id, position)
            .is_none());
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

#[derive(Clone, Debug, Default)]
pub struct ManagedScriptStore {
    entities: HashMap<Entity, ManagedEntityScripts>,
    insertion_order: Vec<Option<ManagedScriptKey>>,
    insertion_positions: HashMap<ManagedScriptKey, usize>,
    insertion_tombstones: usize,
    len: usize,
    topology_revision: u64,
    next_attachment_identity: u64,
    next_insertion_sequence: u64,
}

#[derive(Debug)]
pub struct ClonedManagedScript {
    pub script_type_id: ScriptTypeId,
    pub enabled: bool,
    pub fixed_fields: Vec<u8>,
}

impl ManagedScriptStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn push_global_order(&mut self, key: ManagedScriptKey) {
        let position = self.insertion_order.len();
        self.insertion_order.push(Some(key));
        debug_assert!(self.insertion_positions.insert(key, position).is_none());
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
            self.insertion_positions.insert(
                key.expect("compacted order contains only live scripts"),
                position,
            );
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
        let enabled = entry.slot.is_enabled();
        let attachment_identity = self.take_attachment_identity();
        let entry = self
            .get_mut(entity, script_type_id)
            .expect("neutralized entry was checked above");
        entry.slot = ScriptSlot {
            enabled: u8::from(enabled),
            ..slot
        };
        entry.lifecycle_active = enabled;
        entry.attachment_identity = attachment_identity;
        entry.attachment_lineage = attachment_identity;
        self.bump_topology_revision();
        Ok(true)
    }

    pub fn neutralize(
        &mut self,
        entity: Entity,
        script_type_id: ScriptTypeId,
    ) -> Option<ScriptSlot> {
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

    pub fn get_mut(
        &mut self,
        entity: Entity,
        script_type_id: ScriptTypeId,
    ) -> Option<&mut ManagedScriptEntry> {
        self.entities
            .get_mut(&entity)?
            .entries
            .get_mut(&script_type_id)
    }

    pub fn remove(
        &mut self,
        entity: Entity,
        script_type_id: ScriptTypeId,
    ) -> Option<ManagedScriptEntry> {
        let (entry, remove_entity) = {
            let scripts = self.entities.get_mut(&entity)?;
            let entry = scripts.entries.remove(&script_type_id)?;
            scripts.remove_order(script_type_id);
            scripts.dynamic_fields.remove_script(script_type_id.0);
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
            unordered.sort_unstable_by_key(|(script_type_id, _)| script_type_id.0);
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

    pub fn clone_entity_storage(
        &mut self,
        source: Entity,
        cloned: Entity,
    ) -> Vec<ClonedManagedScript> {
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
                    ManagedScriptEntry::new(slot, source.fixed_fields.clone()),
                    source.slot.is_enabled(),
                ))
            })
            .collect::<Vec<_>>();
        if values.is_empty() {
            return Vec::new();
        }

        let mut scripts = ManagedEntityScripts {
            entries: HashMap::with_capacity(values.len()),
            insertion_order: Vec::with_capacity(values.len()),
            insertion_positions: HashMap::with_capacity(values.len()),
            insertion_tombstones: 0,
            dynamic_fields,
        };
        let mut cloned_scripts = Vec::with_capacity(values.len());
        for (script_type_id, mut entry, enabled) in values {
            entry.attachment_lineage = self.take_attachment_identity();
            entry.insertion_sequence = self.take_insertion_sequence();
            cloned_scripts.push(ClonedManagedScript {
                script_type_id,
                enabled,
                fixed_fields: entry.fixed_fields.clone(),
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

    pub fn scripts_for_entity(
        &self,
        entity: Entity,
    ) -> impl Iterator<Item = (ScriptTypeId, &ManagedScriptEntry)> {
        self.entities.get(&entity).into_iter().flat_map(|scripts| {
            scripts
                .insertion_order
                .iter()
                .filter_map(|type_id| *type_id)
                .filter_map(move |type_id| {
                    scripts.entries.get(&type_id).map(|entry| (type_id, entry))
                })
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

    pub fn topology_revision(&self) -> u64 {
        self.topology_revision
    }

    pub fn reconcile_reload_snapshot(&mut self, snapshot: &Self) {
        let topology_revision = self.topology_revision;
        let next_attachment_identity = self
            .next_attachment_identity
            .max(snapshot.next_attachment_identity);
        let next_insertion_sequence = self
            .next_insertion_sequence
            .max(snapshot.next_insertion_sequence);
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
                    .map(|fields| fields.clone_script(script_type_id.0))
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
                    .replace_script_from(script_type_id.0, dynamic);
            }
        }

        reconciled.next_attachment_identity = next_attachment_identity;
        reconciled.next_insertion_sequence = next_insertion_sequence;
        reconciled.topology_revision = topology_revision;
        reconciled.bump_topology_revision();
        *self = reconciled;
    }

    fn bump_topology_revision(&mut self) {
        self.topology_revision = self.topology_revision.wrapping_add(1);
        if self.topology_revision == 0 {
            self.topology_revision = 1;
        }
    }
}

impl Resource for ManagedScriptStore {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dynamic_script_fields::DynamicFieldValue;
    use crate::script_host::{CallbackMask, GCHandle};

    fn entry(entity: Entity, handle: u64, fixed: &[u8]) -> ManagedScriptEntry {
        ManagedScriptEntry::new(
            ScriptSlot::new(
                GCHandle(handle),
                (u64::from(entity.generation()) << 32) | u64::from(entity.index()),
                CallbackMask::ALL,
            ),
            fixed.to_vec(),
        )
    }

    fn set_dynamic(
        store: &mut ManagedScriptStore,
        entity: Entity,
        script_type_id: ScriptTypeId,
        value: u8,
    ) {
        store
            .dynamic_fields_mut(entity)
            .expect("script entity has dynamic storage")
            .set(
                script_type_id.0,
                "value".to_string(),
                DynamicFieldValue::binary(vec![value]),
            );
    }

    fn dynamic_value(
        store: &ManagedScriptStore,
        entity: Entity,
        script_type_id: ScriptTypeId,
    ) -> u8 {
        store
            .dynamic_fields(entity)
            .and_then(|fields| fields.get(script_type_id.0, "value"))
            .and_then(|value| value.bytes.first())
            .copied()
            .expect("dynamic test value is present")
    }

    #[test]
    fn insert_remove_and_iteration_preserve_entity_membership() {
        let entity = Entity::new(7, 2);
        let first = ScriptTypeId(10);
        let second = ScriptTypeId(20);
        let mut store = ManagedScriptStore::new();

        store
            .insert(entity, first, entry(entity, 1, &[1, 2]), 2)
            .unwrap();
        store
            .insert(entity, second, entry(entity, 2, &[]), 0)
            .unwrap();

        assert_eq!(store.len(), 2);
        assert_eq!(
            store
                .scripts_for_entity(entity)
                .map(|(type_id, value)| (type_id, value.slot().gc_handle))
                .collect::<Vec<_>>(),
            vec![(first, 1), (second, 2)]
        );
        assert_eq!(store.remove(entity, first).unwrap().fixed_fields(), &[1, 2]);
        assert!(!store.contains(entity, first));
        assert!(store.contains(entity, second));
        assert_eq!(store.remove_entity(entity).len(), 1);
        assert!(store.is_empty());
    }

    #[test]
    fn duplicate_and_size_mismatch_do_not_mutate_store() {
        let entity = Entity::new(3, 1);
        let type_id = ScriptTypeId(10);
        let mut store = ManagedScriptStore::new();
        assert_eq!(
            store.insert(entity, type_id, entry(entity, 1, &[1]), 2),
            Err(ManagedScriptStoreError::FixedFieldSizeMismatch {
                expected: 2,
                actual: 1,
            })
        );
        assert!(store.is_empty());
        store
            .insert(entity, type_id, entry(entity, 1, &[]), 0)
            .unwrap();
        assert_eq!(
            store.insert(entity, type_id, entry(entity, 2, &[]), 0),
            Err(ManagedScriptStoreError::AlreadyAttached)
        );
        assert_eq!(store.get(entity, type_id).unwrap().slot().gc_handle, 1);
    }

    #[test]
    fn global_iteration_order_survives_removal_and_appends_reattachment() {
        let first_entity = Entity::new(1, 1);
        let second_entity = Entity::new(2, 1);
        let first_type = ScriptTypeId(10);
        let second_type = ScriptTypeId(20);
        let mut store = ManagedScriptStore::new();

        store
            .insert(second_entity, first_type, entry(second_entity, 1, &[]), 0)
            .unwrap();
        store
            .insert(first_entity, first_type, entry(first_entity, 2, &[]), 0)
            .unwrap();
        store
            .insert(second_entity, second_type, entry(second_entity, 3, &[]), 0)
            .unwrap();

        let order = |store: &ManagedScriptStore| {
            store
                .iter()
                .map(|(entity, type_id, entry)| (entity, type_id, entry.slot().gc_handle))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            order(&store),
            vec![
                (second_entity, first_type, 1),
                (first_entity, first_type, 2),
                (second_entity, second_type, 3),
            ]
        );
        assert_eq!(
            store
                .iter()
                .map(|(_, _, entry)| entry.insertion_sequence())
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );

        store.remove(second_entity, first_type).unwrap();
        store
            .insert(second_entity, first_type, entry(second_entity, 4, &[]), 0)
            .unwrap();
        assert_eq!(
            order(&store),
            vec![
                (first_entity, first_type, 2),
                (second_entity, second_type, 3),
                (second_entity, first_type, 4),
            ]
        );
        assert_eq!(
            store
                .iter()
                .map(|(_, _, entry)| entry.insertion_sequence())
                .collect::<Vec<_>>(),
            vec![2, 3, 4]
        );
    }

    #[test]
    fn attachment_identity_changes_for_each_live_attachment_and_clears_for_placeholders() {
        let source = Entity::new(1, 1);
        let cloned = Entity::new(2, 1);
        let script_type_id = ScriptTypeId(10);
        let mut store = ManagedScriptStore::new();

        store
            .insert(source, script_type_id, entry(source, 1, &[1, 2]), 2)
            .unwrap();
        let insertion_sequence = store
            .get(source, script_type_id)
            .unwrap()
            .insertion_sequence();
        let first_identity = store
            .get(source, script_type_id)
            .unwrap()
            .attachment_identity();
        assert_ne!(first_identity, 0);

        store.neutralize(source, script_type_id).unwrap();
        assert_eq!(
            store
                .get(source, script_type_id)
                .unwrap()
                .attachment_identity(),
            0
        );

        let placeholder = ScriptSlot::new(GCHandle(0), 0, CallbackMask::ALL);
        assert_eq!(
            store.adopt_neutralized(source, script_type_id, placeholder, 2),
            Err(ManagedScriptStoreError::ZeroHandle)
        );
        assert_eq!(
            store
                .get(source, script_type_id)
                .unwrap()
                .attachment_identity(),
            0
        );

        let replacement = ScriptSlot::new(GCHandle(2), 0, CallbackMask::ALL);
        assert!(store
            .adopt_neutralized(source, script_type_id, replacement, 2)
            .unwrap());
        assert_eq!(
            store
                .get(source, script_type_id)
                .unwrap()
                .insertion_sequence(),
            insertion_sequence
        );
        let second_identity = store
            .get(source, script_type_id)
            .unwrap()
            .attachment_identity();
        assert_ne!(second_identity, 0);
        assert_ne!(second_identity, first_identity);

        store.clone_entity_storage(source, cloned);
        let cloned_entry = store.get(cloned, script_type_id).unwrap();
        assert_eq!(cloned_entry.slot().gc_handle, 0);
        assert_eq!(cloned_entry.attachment_identity(), 0);

        let cloned_slot = ScriptSlot::new(GCHandle(3), 0, CallbackMask::ALL);
        assert!(store
            .adopt_neutralized(cloned, script_type_id, cloned_slot, 2)
            .unwrap());
        let cloned_identity = store
            .get(cloned, script_type_id)
            .unwrap()
            .attachment_identity();
        assert_ne!(cloned_identity, 0);
        assert_ne!(cloned_identity, second_identity);

        let removed = store.remove(source, script_type_id).unwrap();
        store.insert(source, script_type_id, removed, 2).unwrap();
        let reattached_identity = store
            .get(source, script_type_id)
            .unwrap()
            .attachment_identity();
        assert_ne!(reattached_identity, 0);
        assert_ne!(reattached_identity, second_identity);
        assert_ne!(reattached_identity, cloned_identity);
    }

    #[test]
    fn reload_reconciliation_preserves_original_mutations_and_drops_new_storage() {
        let entity = Entity::new(1, 1);
        let added_entity = Entity::new(2, 1);
        let script_type_id = ScriptTypeId(10);
        let added_type_id = ScriptTypeId(20);
        let mut store = ManagedScriptStore::new();
        store
            .insert(entity, script_type_id, entry(entity, 11, &[1]), 1)
            .unwrap();
        set_dynamic(&mut store, entity, script_type_id, 1);
        let snapshot = store.clone();

        let original = store.get_mut(entity, script_type_id).unwrap();
        original.fixed_fields_mut()[0] = 2;
        original.set_enabled(false);
        set_dynamic(&mut store, entity, script_type_id, 2);
        store
            .insert(
                added_entity,
                added_type_id,
                entry(added_entity, 22, &[9]),
                1,
            )
            .unwrap();
        let added_identity = store
            .get(added_entity, added_type_id)
            .unwrap()
            .attachment_identity();
        let revision_before = store.topology_revision();

        store.reconcile_reload_snapshot(&snapshot);

        let original = store.get(entity, script_type_id).unwrap();
        assert_eq!(original.slot().gc_handle, 0);
        assert!(!original.slot().is_enabled());
        assert_eq!(original.fixed_fields(), &[2]);
        assert_eq!(dynamic_value(&store, entity, script_type_id), 2);
        assert!(!store.contains(added_entity, added_type_id));
        assert_eq!(store.len(), 1);
        assert_ne!(store.topology_revision(), revision_before);

        assert!(store
            .adopt_neutralized(
                entity,
                script_type_id,
                ScriptSlot::new(GCHandle(33), 0, CallbackMask::ALL),
                1,
            )
            .unwrap());
        assert_ne!(
            store
                .get(entity, script_type_id)
                .unwrap()
                .attachment_identity(),
            added_identity
        );
        assert!(!store
            .get(entity, script_type_id)
            .unwrap()
            .slot()
            .is_enabled());
    }

    #[test]
    fn reload_reconciliation_restores_missing_and_replaced_originals() {
        let replaced_entity = Entity::new(1, 1);
        let missing_entity = Entity::new(2, 1);
        let script_type_id = ScriptTypeId(10);
        let mut store = ManagedScriptStore::new();
        for (entity, fixed, dynamic) in [(replaced_entity, 1, 3), (missing_entity, 2, 4)] {
            store
                .insert(
                    entity,
                    script_type_id,
                    entry(entity, u64::from(fixed), &[fixed]),
                    1,
                )
                .unwrap();
            set_dynamic(&mut store, entity, script_type_id, dynamic);
        }
        let snapshot = store.clone();

        store.remove(replaced_entity, script_type_id).unwrap();
        store
            .insert(
                replaced_entity,
                script_type_id,
                entry(replaced_entity, 99, &[9]),
                1,
            )
            .unwrap();
        set_dynamic(&mut store, replaced_entity, script_type_id, 9);
        let replacement_identity = store
            .get(replaced_entity, script_type_id)
            .unwrap()
            .attachment_identity();
        store.remove(missing_entity, script_type_id).unwrap();

        store.reconcile_reload_snapshot(&snapshot);

        for (entity, fixed, dynamic) in [(replaced_entity, 1, 3), (missing_entity, 2, 4)] {
            let original = store.get(entity, script_type_id).unwrap();
            assert_eq!(original.slot().gc_handle, 0);
            assert_eq!(original.fixed_fields(), &[fixed]);
            assert_eq!(dynamic_value(&store, entity, script_type_id), dynamic);
        }
        assert!(store
            .adopt_neutralized(
                replaced_entity,
                script_type_id,
                ScriptSlot::new(GCHandle(100), 0, CallbackMask::ALL),
                1,
            )
            .unwrap());
        assert_ne!(
            store
                .get(replaced_entity, script_type_id)
                .unwrap()
                .attachment_identity(),
            replacement_identity
        );
    }

    #[test]
    fn reload_reconciliation_rejects_same_key_placeholder_replacement() {
        let entity = Entity::new(1, 1);
        let script_type_id = ScriptTypeId(10);
        let mut store = ManagedScriptStore::new();
        store
            .insert(entity, script_type_id, entry(entity, 0, &[1]), 1)
            .unwrap();
        let snapshot = store.clone();

        store.remove(entity, script_type_id).unwrap();
        store
            .insert(entity, script_type_id, entry(entity, 0, &[9]), 1)
            .unwrap();
        store.reconcile_reload_snapshot(&snapshot);

        let original = store.get(entity, script_type_id).unwrap();
        assert_eq!(original.slot().gc_handle, 0);
        assert_eq!(original.fixed_fields(), &[1]);
    }

    #[test]
    fn removing_16384_entries_keeps_stable_order_and_bounded_bookkeeping() {
        const ENTRY_COUNT: usize = 16_384;

        fn assert_bounded(store: &ManagedScriptStore, entity: Entity) {
            assert_eq!(store.insertion_positions.len(), store.len());
            assert!(store.insertion_order.len() <= store.len().saturating_mul(2));
            if let Some(scripts) = store.entities.get(&entity) {
                assert_eq!(scripts.insertion_positions.len(), scripts.entries.len());
                assert!(scripts.insertion_order.len() <= scripts.entries.len().saturating_mul(2));
            } else {
                assert_eq!(store.len(), 0);
            }
        }

        let entity = Entity::new(7, 1);
        let mut store = ManagedScriptStore::new();
        for index in 0..ENTRY_COUNT {
            let script_type_id = ScriptTypeId(index as u64 + 1);
            store
                .insert(
                    entity,
                    script_type_id,
                    entry(entity, index as u64 + 1, &[]),
                    0,
                )
                .unwrap();
        }
        assert_bounded(&store, entity);

        for index in (0..ENTRY_COUNT).step_by(2) {
            assert!(store
                .remove(entity, ScriptTypeId(index as u64 + 1))
                .is_some());
            assert_bounded(&store, entity);
        }

        let retained = (1..ENTRY_COUNT)
            .step_by(2)
            .map(|index| ScriptTypeId(index as u64 + 1))
            .collect::<Vec<_>>();
        assert_eq!(
            store
                .scripts_for_entity(entity)
                .map(|(script_type_id, _)| script_type_id)
                .collect::<Vec<_>>(),
            retained
        );

        for index in (0..ENTRY_COUNT).step_by(2) {
            let script_type_id = ScriptTypeId(index as u64 + 1);
            store
                .insert(
                    entity,
                    script_type_id,
                    entry(entity, index as u64 + 1, &[]),
                    0,
                )
                .unwrap();
            assert_bounded(&store, entity);
        }

        let expected = retained
            .into_iter()
            .chain(
                (0..ENTRY_COUNT)
                    .step_by(2)
                    .map(|index| ScriptTypeId(index as u64 + 1)),
            )
            .collect::<Vec<_>>();
        assert_eq!(
            store
                .iter()
                .map(|(_, script_type_id, _)| script_type_id)
                .collect::<Vec<_>>(),
            expected
        );
        assert_bounded(&store, entity);

        assert_eq!(
            store
                .remove_entity(entity)
                .into_iter()
                .map(|(script_type_id, _)| script_type_id)
                .collect::<Vec<_>>(),
            expected
        );
        assert!(store.is_empty());
        assert!(store.insertion_order.is_empty());
        assert!(store.insertion_positions.is_empty());
        assert_eq!(store.insertion_tombstones, 0);
    }
}

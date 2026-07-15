use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::ComponentHook;
use acacia_ecs::{ChangeReader, Disabled, DisabledByParent, Resource, World};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::ManagedScriptStore;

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
    rebuild_count: u64,
    metadata_sync_count: u64,
    #[cfg(test)]
    derived_rebuild_count: u64,
}

impl ScriptDispatchIndex {
    pub fn empty(observed_type_revision: u64) -> Self {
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
        let mut index = Self::empty(type_map.dispatch_revision());
        let Some(store) = world.get_resource::<ManagedScriptStore>() else {
            index.rebuild_count = 1;
            return index;
        };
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

    fn synchronize_metadata(&mut self, world: &World) {
        let type_map = world.resource::<ScriptTypeMap>();
        if self.observed_type_revision == type_map.dispatch_revision() {
            return;
        }
        let metadata: HashMap<ScriptTypeId, (i32, u32, u8)> = type_map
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
            .flat_map(ManagedScriptStore::iter)
            .filter_map(|(entity, script_type_id, stored)| {
                let &(execution_order, registration_index, callback_mask) =
                    metadata.get(&script_type_id)?;
                let slot = *stored.slot();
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
                    stored.attachment_identity(),
                    stored.insertion_sequence(),
                    slot,
                    execution_order,
                    registration_index,
                    callback_mask,
                    active_in_hierarchy,
                ))
            })
            .collect::<Vec<_>>();
        for (
            key,
            attachment_identity,
            insertion_sequence,
            slot,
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
                    enabled: slot.enabled,
                    started: slot.started,
                    script_type_id: key.script_type_id.0,
                    active_in_hierarchy,
                    phase_active_in_hierarchy: active_in_hierarchy,
                },
            });
        }
        self.order_dirty = true;
        self.phase_indexes_dirty = true;
        self.observed_type_revision = type_map.dispatch_revision();
        self.metadata_sync_count = self.metadata_sync_count.wrapping_add(1);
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

#[derive(Default)]
struct ScriptDispatchHooks {
    activity_installed: bool,
    #[cfg(test)]
    installation_count: u64,
}

impl Resource for ScriptDispatchHooks {}

fn install_dispatch_hooks(world: &mut World) {
    if world
        .get_resource::<ScriptDispatchHooks>()
        .is_some_and(|hooks| hooks.activity_installed)
    {
        return;
    }

    let mut hooks = world
        .remove_resource::<ScriptDispatchHooks>()
        .unwrap_or_default();

    for component_id in [
        ComponentTypeId::of::<Disabled>(),
        ComponentTypeId::of::<DisabledByParent>(),
    ] {
        world.on_add(
            component_id,
            ComponentHook {
                label: "script_dispatch_activity_added",
                callback: Arc::new(|world, entity| {
                    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
                        index.mark_activity_dirty(entity);
                    }
                }),
            },
        );
        world.on_remove(
            component_id,
            ComponentHook {
                label: "script_dispatch_activity_removed",
                callback: Arc::new(|world, entity| {
                    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
                        index.mark_activity_dirty(entity);
                    }
                }),
            },
        );
    }
    hooks.activity_installed = true;

    #[cfg(test)]
    {
        hooks.installation_count = hooks.installation_count.wrapping_add(1);
    }

    world.insert_resource(hooks);
}

pub(crate) fn ensure_dispatch_index(world: &mut World) -> bool {
    if world.get_resource::<ScriptTypeMap>().is_none() {
        world.remove_resource::<ScriptDispatchIndex>();
        return false;
    }
    install_dispatch_hooks(world);
    if world.get_resource::<ScriptDispatchIndex>().is_none() {
        let index = ScriptDispatchIndex::rebuilt(world);
        world.insert_resource(index);
        return true;
    }
    let revision = world
        .get_resource::<ScriptTypeMap>()
        .expect("script type map checked above")
        .dispatch_revision();
    let index = world.resource::<ScriptDispatchIndex>();
    if index.observed_type_revision == revision && !index.order_dirty && !index.phase_indexes_dirty
    {
        return true;
    }
    let mut index = world.remove_resource::<ScriptDispatchIndex>().unwrap();
    if index.observed_type_revision != revision {
        index.synchronize_metadata(world);
    }
    index.prepare_dispatch();
    world.insert_resource(index);
    true
}

pub(crate) fn index_attached_script(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    slot: &ScriptSlot,
) {
    let attachment_metadata = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| store.get(entity, script_type_id))
        .map(|entry| (entry.attachment_identity(), entry.insertion_sequence()))
        .unwrap_or((0, 0));
    let Some(mut index) = world.remove_resource::<ScriptDispatchIndex>() else {
        return;
    };
    if let Some(type_map) = world.get_resource::<ScriptTypeMap>() {
        index.upsert(
            entity,
            script_type_id,
            attachment_metadata.0,
            attachment_metadata.1,
            slot,
            type_map,
            world.is_active_in_hierarchy(entity),
        );
    }
    world.insert_resource(index);
}

pub(crate) fn refresh_indexed_phase_activity(world: &mut World) -> bool {
    let Some(mut index) = world.remove_resource::<ScriptDispatchIndex>() else {
        return false;
    };
    index.capture_activity_changes(world);
    index.refresh_phase_activity(world);
    index.prepare_dispatch();
    world.insert_resource(index);
    true
}

pub(crate) fn remove_indexed_script(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
) {
    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
        index.remove(DispatchIndexKey {
            entity,
            script_type_id,
        });
    }
}

pub(crate) fn remove_indexed_entity(world: &mut World, entity: Entity) {
    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
        index.remove_entity(entity);
    }
}

pub(crate) fn set_indexed_enabled(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    enabled: bool,
) {
    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
        index.set_enabled(
            DispatchIndexKey {
                entity,
                script_type_id,
            },
            enabled,
        );
    }
}

pub(crate) fn indexed_handles_for_entity(
    world: &World,
    entity: Entity,
    enabled_only: bool,
) -> Option<Vec<u64>> {
    if super::teardown::is_entity_retiring(world, entity) {
        return Some(Vec::new());
    }
    world.get_resource::<ScriptDispatchIndex>().map(|index| {
        let Some(store) = world.get_resource::<ManagedScriptStore>() else {
            return Vec::new();
        };
        index
            .handles_for_entity(store, entity, enabled_only)
            .unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use acacia_scripting_core::script_host::GCHandle;
    use acacia_scripting_core::ManagedScriptEntry;

    use super::*;

    const LAYOUT_FINGERPRINT: u64 = 0x2c9e_4971_a62f_8d10;

    fn register(map: &mut ScriptTypeMap, script_type_id: ScriptTypeId, mask: CallbackMask) {
        map.register(
            script_type_id,
            format!("Script{}", script_type_id.0),
            LAYOUT_FINGERPRINT,
            mask,
        );
    }

    fn slot(entity: Entity, gc_handle: u64, mask: CallbackMask) -> ScriptSlot {
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let mut slot = ScriptSlot::new(GCHandle(gc_handle), entity_bits, mask);
        slot.started = 1;
        slot
    }

    #[test]
    fn dispatch_activity_hooks_install_once_across_metadata_revisions() {
        let mut world = World::new();
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");

        let mut map = ScriptTypeMap::new();
        register(
            &mut map,
            ScriptTypeId(1),
            CallbackMask(CallbackMask::CB_UPDATE),
        );
        world.insert_resource(map);

        assert!(ensure_dispatch_index(&mut world));
        assert_eq!(
            world.resource::<ScriptDispatchHooks>().installation_count,
            1
        );

        for _ in 0..4_096 {
            assert!(ensure_dispatch_index(&mut world));
        }
        assert_eq!(
            world.resource::<ScriptDispatchHooks>().installation_count,
            1
        );

        register(
            world.resource_mut::<ScriptTypeMap>(),
            ScriptTypeId(2),
            CallbackMask(CallbackMask::CB_FIXED),
        );
        assert!(ensure_dispatch_index(&mut world));

        let hooks = world.resource::<ScriptDispatchHooks>();
        assert_eq!(hooks.installation_count, 1);
    }

    #[test]
    fn replacing_or_removing_type_map_preserves_installed_activity_hooks() {
        let mut world = World::new();
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");

        let mut original_map = ScriptTypeMap::new();
        register(&mut original_map, ScriptTypeId(10), CallbackMask::ALL);
        world.insert_resource(original_map);
        assert!(ensure_dispatch_index(&mut world));

        let mut replacement_map = ScriptTypeMap::new();
        register(&mut replacement_map, ScriptTypeId(20), CallbackMask::ALL);
        world.insert_resource(replacement_map);
        assert!(ensure_dispatch_index(&mut world));

        let hooks = world.resource::<ScriptDispatchHooks>();
        assert_eq!(hooks.installation_count, 1);

        world.remove_resource::<ScriptTypeMap>();
        assert!(!ensure_dispatch_index(&mut world));
        assert!(world.get_resource::<ScriptDispatchIndex>().is_none());
        assert_eq!(
            world.resource::<ScriptDispatchHooks>().installation_count,
            1
        );

        let mut restored_map = ScriptTypeMap::new();
        register(&mut restored_map, ScriptTypeId(30), CallbackMask::ALL);
        world.insert_resource(restored_map);
        assert!(ensure_dispatch_index(&mut world));

        let hooks = world.resource::<ScriptDispatchHooks>();
        assert_eq!(hooks.installation_count, 1);
    }

    #[test]
    fn metadata_revision_reorders_without_rebuilding() {
        let type_a = ScriptTypeId(1);
        let type_b = ScriptTypeId(2);
        let mut map = ScriptTypeMap::new();
        register(&mut map, type_a, CallbackMask::ALL);
        register(&mut map, type_b, CallbackMask::ALL);
        let entity_a = Entity::new(1, 1);
        let entity_b = Entity::new(2, 1);
        let mut index = ScriptDispatchIndex::empty(map.dispatch_revision());
        index.upsert(
            entity_b,
            type_b,
            20,
            20,
            &slot(entity_b, 20, CallbackMask::ALL),
            &map,
            true,
        );
        index.upsert(
            entity_a,
            type_a,
            10,
            10,
            &slot(entity_a, 10, CallbackMask::ALL),
            &map,
            true,
        );
        index.prepare_dispatch();
        assert_eq!(
            index
                .ordered()
                .map(|entry| entry.gc_handle)
                .collect::<Vec<_>>(),
            vec![10, 20]
        );

        map.set_execution_order(type_b, -10);
        index.upsert(
            entity_a,
            type_a,
            10,
            10,
            &slot(entity_a, 10, CallbackMask::ALL),
            &map,
            true,
        );
        let mut world = World::new();
        world.insert_resource(map);
        index.synchronize_metadata(&world);
        index.prepare_dispatch();

        assert_eq!(
            index
                .ordered()
                .map(|entry| entry.gc_handle)
                .collect::<Vec<_>>(),
            vec![20, 10]
        );
        assert_eq!(index.rebuild_count(), 0);
        assert_eq!(index.metadata_sync_count(), 1);
    }

    #[test]
    fn metadata_sync_readds_live_storage_when_type_is_reregistered() {
        let script_type = ScriptTypeId(21);
        let mut world = World::new();
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");
        let mut map = ScriptTypeMap::new();
        register(&mut map, script_type, CallbackMask(CallbackMask::CB_UPDATE));
        world.insert_resource(map);
        let entity = world.spawn();
        let script_slot = slot(entity, 21, CallbackMask(CallbackMask::CB_UPDATE));
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                entity,
                script_type,
                ManagedScriptEntry::new(script_slot, Vec::new()),
                0,
            )
            .unwrap();
        world.insert_resource(store);

        assert!(ensure_dispatch_index(&mut world));
        assert_eq!(world.resource::<ScriptDispatchIndex>().len(), 1);

        let map = world.resource_mut::<ScriptTypeMap>();
        map.begin_registration_set();
        map.commit_registration_set();
        assert!(ensure_dispatch_index(&mut world));
        assert!(world.resource::<ScriptDispatchIndex>().is_empty());
        assert!(world
            .resource::<ManagedScriptStore>()
            .contains(entity, script_type));

        let map = world.resource_mut::<ScriptTypeMap>();
        map.begin_registration_set();
        register(map, script_type, CallbackMask(CallbackMask::CB_FIXED));
        map.commit_registration_set();
        assert!(ensure_dispatch_index(&mut world));

        let index = world.resource::<ScriptDispatchIndex>();
        assert_eq!(index.len(), 1);
        assert_eq!(
            index
                .tick_phase(CallbackMask::CB_FIXED)
                .map(|entry| entry.gc_handle)
                .collect::<Vec<_>>(),
            vec![21]
        );
        assert_eq!(
            index
                .update_phase()
                .map(|entry| entry.gc_handle)
                .collect::<Vec<_>>(),
            Vec::<u64>::new()
        );
    }

    #[test]
    fn full_rebuild_uses_registered_callback_mask_instead_of_stale_slot_mask() {
        let script_type = ScriptTypeId(22);
        let mut world = World::new();
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");
        let mut map = ScriptTypeMap::new();
        register(&mut map, script_type, CallbackMask(CallbackMask::CB_FIXED));
        world.insert_resource(map);
        let entity = world.spawn();
        let stale_slot = slot(entity, 22, CallbackMask(CallbackMask::CB_LATE));
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                entity,
                script_type,
                ManagedScriptEntry::new(stale_slot, Vec::new()),
                0,
            )
            .unwrap();
        world.insert_resource(store);

        assert!(ensure_dispatch_index(&mut world));

        let index = world.resource::<ScriptDispatchIndex>();
        let entry = index.ordered().next().expect("rebuilt script entry");
        assert_eq!(entry.callback_mask, CallbackMask::CB_FIXED);
        assert_eq!(index.tick_phase(CallbackMask::CB_FIXED).count(), 1);
        assert_eq!(index.tick_phase(CallbackMask::CB_LATE).count(), 0);
    }

    #[test]
    fn delayed_placeholder_adoption_keeps_store_order_after_rebuild() {
        let script_type = ScriptTypeId(22);
        let mask = CallbackMask(CallbackMask::CB_UPDATE);
        let mut world = World::new();
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");
        let early = world.spawn();
        let late = world.spawn();

        let mut map = ScriptTypeMap::new();
        register(&mut map, script_type, mask);
        world.insert_resource(map);

        let placeholder = slot(early, 0, mask);
        let late_slot = slot(late, 20, mask);
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                early,
                script_type,
                ManagedScriptEntry::new(placeholder, Vec::new()),
                0,
            )
            .unwrap();
        store
            .insert(
                late,
                script_type,
                ManagedScriptEntry::new(late_slot, Vec::new()),
                0,
            )
            .unwrap();
        world.insert_resource(store);

        assert!(ensure_dispatch_index(&mut world));
        let adopted = slot(early, 10, mask);
        assert!(world
            .resource_mut::<ManagedScriptStore>()
            .adopt_neutralized(early, script_type, adopted, 0)
            .unwrap());
        index_attached_script(&mut world, early, script_type, &adopted);
        assert!(ensure_dispatch_index(&mut world));
        let hot_order = world
            .resource::<ScriptDispatchIndex>()
            .ordered()
            .map(|entry| entry.gc_handle)
            .collect::<Vec<_>>();
        assert_eq!(hot_order, vec![10, 20]);

        world.remove_resource::<ScriptDispatchIndex>();
        assert!(ensure_dispatch_index(&mut world));
        let rebuilt_order = world
            .resource::<ScriptDispatchIndex>()
            .ordered()
            .map(|entry| entry.gc_handle)
            .collect::<Vec<_>>();
        assert_eq!(rebuilt_order, hot_order);
    }

    #[test]
    fn enable_remove_and_entity_lookup_are_incremental() {
        let script_type = ScriptTypeId(3);
        let mut map = ScriptTypeMap::new();
        register(&mut map, script_type, CallbackMask::ALL);
        let mut world = World::new();
        let entity = world.spawn();
        let script_slot = slot(entity, 30, CallbackMask::ALL);
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                entity,
                script_type,
                ManagedScriptEntry::new(script_slot, Vec::new()),
                0,
            )
            .unwrap();
        world.insert_resource(store);
        let mut index = ScriptDispatchIndex::empty(map.dispatch_revision());
        index.upsert(entity, script_type, 30, 30, &script_slot, &map, true);

        assert_eq!(
            index.handles_for_entity(world.resource::<ManagedScriptStore>(), entity, true),
            Some(vec![30])
        );
        world
            .resource_mut::<ManagedScriptStore>()
            .get_mut(entity, script_type)
            .unwrap()
            .set_enabled(false);
        index.set_enabled(
            DispatchIndexKey {
                entity,
                script_type_id: script_type,
            },
            false,
        );
        assert_eq!(
            index.handles_for_entity(world.resource::<ManagedScriptStore>(), entity, true),
            Some(Vec::new())
        );
        assert_eq!(
            index.handles_for_entity(world.resource::<ManagedScriptStore>(), entity, false),
            Some(vec![30])
        );
        index.remove_entity(entity);
        assert!(index.is_empty());
        assert_eq!(
            index.handles_for_entity(world.resource::<ManagedScriptStore>(), entity, false),
            None
        );
    }

    #[test]
    fn phase_indexes_skip_unrelated_started_scripts() {
        let mut map = ScriptTypeMap::new();
        let update_type = ScriptTypeId(10);
        let fixed_type = ScriptTypeId(11);
        let late_type = ScriptTypeId(12);
        let idle_type = ScriptTypeId(13);
        register(&mut map, update_type, CallbackMask(CallbackMask::CB_UPDATE));
        register(&mut map, fixed_type, CallbackMask(CallbackMask::CB_FIXED));
        register(&mut map, late_type, CallbackMask(CallbackMask::CB_LATE));
        register(&mut map, idle_type, CallbackMask(0));
        let entity = Entity::new(4, 1);
        let mut index = ScriptDispatchIndex::empty(map.dispatch_revision());
        for (script_type_id, handle, mask) in [
            (update_type, 10, CallbackMask(CallbackMask::CB_UPDATE)),
            (fixed_type, 11, CallbackMask(CallbackMask::CB_FIXED)),
            (late_type, 12, CallbackMask(CallbackMask::CB_LATE)),
            (idle_type, 13, CallbackMask(0)),
        ] {
            index.upsert(
                entity,
                script_type_id,
                handle,
                handle,
                &slot(entity, handle, mask),
                &map,
                true,
            );
        }
        index.prepare_dispatch();

        assert_eq!(
            index
                .update_phase()
                .map(|entry| entry.gc_handle)
                .collect::<Vec<_>>(),
            vec![10]
        );
        assert_eq!(
            index
                .tick_phase(CallbackMask::CB_FIXED)
                .map(|entry| entry.gc_handle)
                .collect::<Vec<_>>(),
            vec![11]
        );
        assert_eq!(
            index
                .tick_phase(CallbackMask::CB_LATE)
                .map(|entry| entry.gc_handle)
                .collect::<Vec<_>>(),
            vec![12]
        );
    }

    #[test]
    fn started_start_only_script_leaves_update_phase_index() {
        let script_type = ScriptTypeId(14);
        let mask = CallbackMask(CallbackMask::CB_START);
        let mut map = ScriptTypeMap::new();
        register(&mut map, script_type, mask);
        let entity = Entity::new(14, 1);
        let mut script_slot = slot(entity, 14, mask);
        script_slot.started = 0;
        let key = DispatchIndexKey {
            entity,
            script_type_id: script_type,
        };
        let mut index = ScriptDispatchIndex::empty(map.dispatch_revision());
        index.upsert(entity, script_type, 14, 14, &script_slot, &map, true);
        index.prepare_dispatch();

        assert_eq!(index.update_phase().count(), 1);

        index.mark_started(&[DispatchAttachmentKey {
            key,
            attachment_identity: 14,
        }]);
        index.prepare_dispatch();

        assert_eq!(index.update_phase().count(), 0);
    }

    #[test]
    fn hot_attach_and_remove_thousands_rebuilds_dense_order_once_per_wave() {
        const SCRIPT_COUNT: usize = 4_096;

        let mut world = World::new();
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");
        world.insert_resource(ScriptTypeMap::new());
        world.insert_resource(ManagedScriptStore::new());
        assert!(ensure_dispatch_index(&mut world));
        let initial_rebuilds = world
            .resource::<ScriptDispatchIndex>()
            .derived_rebuild_count;

        let script_type = ScriptTypeId(15);
        let mask = CallbackMask(CallbackMask::CB_UPDATE);
        register(world.resource_mut::<ScriptTypeMap>(), script_type, mask);

        let mut entities = Vec::with_capacity(SCRIPT_COUNT);
        for index in 0..SCRIPT_COUNT {
            let entity = world.spawn();
            let handle = u64::try_from(index).expect("stress handle") + 1;
            let script_slot = slot(entity, handle, mask);
            world
                .resource_mut::<ManagedScriptStore>()
                .insert(
                    entity,
                    script_type,
                    ManagedScriptEntry::new(script_slot, Vec::new()),
                    0,
                )
                .unwrap();
            index_attached_script(&mut world, entity, script_type, &script_slot);
            entities.push(entity);
        }

        let index = world.resource::<ScriptDispatchIndex>();
        assert_eq!(index.len(), SCRIPT_COUNT);
        assert_eq!(index.derived_rebuild_count, initial_rebuilds);

        assert!(ensure_dispatch_index(&mut world));
        let index = world.resource::<ScriptDispatchIndex>();
        assert_eq!(index.derived_rebuild_count, initial_rebuilds + 1);
        assert_eq!(
            index
                .update_phase()
                .map(|entry| entry.gc_handle)
                .collect::<Vec<_>>(),
            (1..=u64::try_from(SCRIPT_COUNT).expect("stress count")).collect::<Vec<_>>()
        );

        let prepared_rebuilds = index.derived_rebuild_count;
        for entity in entities {
            assert!(world
                .resource_mut::<ManagedScriptStore>()
                .remove(entity, script_type)
                .is_some());
            remove_indexed_script(&mut world, entity, script_type);
        }
        let index = world.resource::<ScriptDispatchIndex>();
        assert!(index.is_empty());
        assert_eq!(index.derived_rebuild_count, prepared_rebuilds);

        assert!(ensure_dispatch_index(&mut world));
        assert_eq!(
            world
                .resource::<ScriptDispatchIndex>()
                .derived_rebuild_count,
            prepared_rebuilds + 1
        );
    }

    #[test]
    fn activity_and_slot_hooks_update_only_the_affected_entity() {
        let script_type = ScriptTypeId(20);
        let mut map = ScriptTypeMap::new();
        register(
            &mut map,
            script_type,
            CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_ON_DISABLE),
        );
        let mut world = World::new();
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");
        let entity = world.spawn();
        let script_slot = slot(
            entity,
            20,
            CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_ON_DISABLE),
        );
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                entity,
                script_type,
                ManagedScriptEntry::new(script_slot, Vec::new()),
                0,
            )
            .unwrap();
        world.insert_resource(store);
        world.insert_resource(map);
        assert!(ensure_dispatch_index(&mut world));
        let attachment_identity = world
            .resource::<ManagedScriptStore>()
            .get(entity, script_type)
            .unwrap()
            .attachment_identity();

        world.set_active(entity, false);
        assert!(refresh_indexed_phase_activity(&mut world));
        assert!(
            !world
                .resource::<ScriptDispatchIndex>()
                .update_phase()
                .next()
                .expect("indexed script")
                .phase_active_in_hierarchy
        );
        let mut transitions = Vec::new();
        let mut index = world.remove_resource::<ScriptDispatchIndex>().unwrap();
        index.collect_active_transitions(&world, &mut transitions);
        world.insert_resource(index);
        assert_eq!(
            transitions,
            vec![(
                DispatchAttachmentKey {
                    key: DispatchIndexKey {
                        entity,
                        script_type_id: script_type,
                    },
                    attachment_identity,
                },
                20,
                script_slot.entity_bits,
                20,
                script_slot.callback_mask,
                false
            )]
        );

        world.set_active(entity, true);
        let mut index = world.remove_resource::<ScriptDispatchIndex>().unwrap();
        index.capture_activity_changes(&world);
        transitions.clear();
        index.collect_active_transitions(&world, &mut transitions);
        world.insert_resource(index);
        world.add_component(entity, DisabledByParent(false));
        let mut index = world.remove_resource::<ScriptDispatchIndex>().unwrap();
        index.capture_activity_changes(&world);
        transitions.clear();
        index.collect_active_transitions(&world, &mut transitions);
        assert!(index.phase_activity_dirty.is_empty());
        assert!(index.transition_activity_dirty.is_empty());
        world.insert_resource(index);

        world
            .get_component_mut::<DisabledByParent>(entity)
            .expect("stable inherited activity state")
            .0 = true;
        assert!(refresh_indexed_phase_activity(&mut world));
        assert!(
            !world
                .resource::<ScriptDispatchIndex>()
                .update_phase()
                .next()
                .expect("indexed script")
                .phase_active_in_hierarchy
        );

        assert!(world
            .resource_mut::<ManagedScriptStore>()
            .remove(entity, script_type)
            .is_some());
        remove_indexed_script(&mut world, entity, script_type);
        assert!(world.resource::<ScriptDispatchIndex>().is_empty());
    }
}

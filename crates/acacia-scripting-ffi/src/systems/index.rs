use std::collections::{BTreeMap, BTreeSet, HashMap};

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{Resource, World};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct DispatchIndexKey {
    pub(crate) entity: Entity,
    pub(crate) component_id: ComponentTypeId,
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
    pub(crate) gc_handle: u64,
    pub(crate) entity_bits: u64,
    pub(crate) callback_mask: u8,
    pub(crate) enabled: u8,
    pub(crate) started: u8,
    pub(crate) script_type_id: u64,
    pub(crate) active_in_hierarchy: bool,
    pub(crate) phase_active_in_hierarchy: bool,
}

pub struct ScriptDispatchIndex {
    ordered: BTreeMap<DispatchSortKey, IndexedScript>,
    positions: HashMap<DispatchIndexKey, DispatchSortKey>,
    by_entity: HashMap<Entity, BTreeSet<DispatchSortKey>>,
    next_sequence: u64,
    observed_type_revision: u64,
    rebuild_count: u64,
    metadata_sync_count: u64,
}

impl ScriptDispatchIndex {
    pub fn empty(observed_type_revision: u64) -> Self {
        Self {
            ordered: BTreeMap::new(),
            positions: HashMap::new(),
            by_entity: HashMap::new(),
            next_sequence: 1,
            observed_type_revision,
            rebuild_count: 0,
            metadata_sync_count: 0,
        }
    }

    fn rebuilt(world: &World) -> Self {
        let Some(type_map) = world.get_resource::<ScriptTypeMap>() else {
            let mut index = Self::empty(0);
            index.rebuild_count = 1;
            return index;
        };
        let mut index = Self::empty(type_map.dispatch_revision());
        for (registration_index, &(component_id, script_type_id)) in
            type_map.iter_script_components().enumerate()
        {
            let execution_order = type_map.execution_order(script_type_id);
            for (entity, pointer) in world.iter_component_by_id(component_id) {
                let slot = unsafe { &*(pointer.cast::<ScriptSlot>()) };
                if slot.gc_handle == 0 {
                    continue;
                }
                index.insert_with_metadata(
                    DispatchIndexKey {
                        entity,
                        component_id,
                    },
                    script_type_id,
                    slot,
                    execution_order,
                    registration_index as u32,
                    world.is_active_in_hierarchy(entity),
                );
            }
        }
        index.rebuild_count = 1;
        index
    }

    fn insert_with_metadata(
        &mut self,
        key: DispatchIndexKey,
        script_type_id: ScriptTypeId,
        slot: &ScriptSlot,
        execution_order: i32,
        registration_index: u32,
        active_in_hierarchy: bool,
    ) {
        let sequence = match self.positions.get(&key) {
            Some(sort_key) => sort_key.sequence,
            None => self.take_sequence(),
        };
        self.remove(key);
        let sort_key = DispatchSortKey {
            execution_order,
            registration_index,
            sequence,
        };
        let indexed = IndexedScript {
            key,
            gc_handle: slot.gc_handle,
            entity_bits: slot.entity_bits,
            callback_mask: slot.callback_mask,
            enabled: slot.enabled,
            started: slot.started,
            script_type_id: script_type_id.0,
            active_in_hierarchy,
            phase_active_in_hierarchy: active_in_hierarchy,
        };
        self.ordered.insert(sort_key, indexed);
        self.positions.insert(key, sort_key);
        self.by_entity
            .entry(key.entity)
            .or_default()
            .insert(sort_key);
    }

    fn take_sequence(&mut self) -> u64 {
        let sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.wrapping_add(1);
        if self.next_sequence == 0 {
            self.next_sequence = 1;
        }
        sequence
    }

    pub(crate) fn upsert(
        &mut self,
        entity: Entity,
        component_id: ComponentTypeId,
        script_type_id: ScriptTypeId,
        slot: &ScriptSlot,
        type_map: &ScriptTypeMap,
        active_in_hierarchy: bool,
    ) {
        if slot.gc_handle == 0 {
            self.remove(DispatchIndexKey {
                entity,
                component_id,
            });
            return;
        }
        let registration_index = type_map
            .iter_script_components()
            .position(|pair| *pair == (component_id, script_type_id))
            .unwrap_or(type_map.len()) as u32;
        self.insert_with_metadata(
            DispatchIndexKey {
                entity,
                component_id,
            },
            script_type_id,
            slot,
            type_map.execution_order(script_type_id),
            registration_index,
            active_in_hierarchy,
        );
    }

    pub(crate) fn remove(&mut self, key: DispatchIndexKey) -> Option<IndexedScript> {
        let sort_key = self.positions.remove(&key)?;
        if let Some(keys) = self.by_entity.get_mut(&key.entity) {
            keys.remove(&sort_key);
            if keys.is_empty() {
                self.by_entity.remove(&key.entity);
            }
        }
        self.ordered.remove(&sort_key)
    }

    pub(crate) fn remove_entity(&mut self, entity: Entity) {
        let Some(sort_keys) = self.by_entity.remove(&entity) else {
            return;
        };
        for sort_key in sort_keys {
            if let Some(entry) = self.ordered.remove(&sort_key) {
                self.positions.remove(&entry.key);
            }
        }
    }

    pub(crate) fn set_enabled(&mut self, key: DispatchIndexKey, enabled: bool) {
        if let Some(sort_key) = self.positions.get(&key).copied() {
            if let Some(entry) = self.ordered.get_mut(&sort_key) {
                entry.enabled = u8::from(enabled);
            }
        }
    }

    pub(crate) fn mark_started(&mut self, key: DispatchIndexKey) {
        if let Some(sort_key) = self.positions.get(&key).copied() {
            if let Some(entry) = self.ordered.get_mut(&sort_key) {
                entry.started = 1;
            }
        }
    }

    pub(crate) fn ordered(&self) -> impl Iterator<Item = &IndexedScript> {
        self.ordered.values()
    }

    pub(crate) fn ordered_mut(&mut self) -> impl Iterator<Item = &mut IndexedScript> {
        self.ordered.values_mut()
    }

    fn refresh_phase_activity(&mut self, world: &World) {
        let mut stale = Vec::new();
        for entry in self.ordered.values_mut() {
            if !world.is_alive(entry.key.entity)
                || !world.has_component_by_id(entry.key.entity, entry.key.component_id)
            {
                stale.push(entry.key);
                continue;
            }
            entry.phase_active_in_hierarchy = world.is_active_in_hierarchy(entry.key.entity);
        }
        for key in stale {
            self.remove(key);
        }
    }

    pub(crate) fn handles_for_entity(
        &self,
        world: &World,
        entity: Entity,
        enabled_only: bool,
    ) -> Option<Vec<u64>> {
        let keys = self.by_entity.get(&entity)?;
        Some(
            keys.iter()
                .filter_map(|sort_key| self.ordered.get(sort_key))
                .filter_map(|entry| {
                    let mut slot = std::mem::MaybeUninit::<ScriptSlot>::uninit();
                    let copied = unsafe {
                        world.get_component_bytes_by_id(
                            entry.key.entity,
                            entry.key.component_id,
                            slot.as_mut_ptr().cast::<u8>(),
                            std::mem::size_of::<ScriptSlot>(),
                        )
                    };
                    if copied != Some(std::mem::size_of::<ScriptSlot>()) {
                        return None;
                    }
                    let slot = unsafe { slot.assume_init() };
                    if slot.gc_handle == 0
                        || slot.entity_bits != entry.entity_bits
                        || (enabled_only && !slot.is_enabled())
                    {
                        return None;
                    }
                    Some(slot.gc_handle)
                })
                .collect(),
        )
    }

    fn synchronize_metadata(&mut self, type_map: &ScriptTypeMap) {
        if self.observed_type_revision == type_map.dispatch_revision() {
            return;
        }
        let metadata: HashMap<ScriptTypeId, (i32, u32, u8)> = type_map
            .iter_script_components()
            .enumerate()
            .map(|(registration_index, &(_, script_type_id))| {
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
        let entries: Vec<(DispatchSortKey, IndexedScript)> =
            std::mem::take(&mut self.ordered).into_iter().collect();
        self.positions.clear();
        self.by_entity.clear();
        for (old_sort_key, mut entry) in entries {
            let script_type_id = ScriptTypeId(entry.script_type_id);
            let Some(&(execution_order, registration_index, callback_mask)) =
                metadata.get(&script_type_id)
            else {
                continue;
            };
            entry.callback_mask = callback_mask;
            let sort_key = DispatchSortKey {
                execution_order,
                registration_index,
                sequence: old_sort_key.sequence,
            };
            self.positions.insert(entry.key, sort_key);
            self.by_entity
                .entry(entry.key.entity)
                .or_default()
                .insert(sort_key);
            self.ordered.insert(sort_key, entry);
        }
        self.observed_type_revision = type_map.dispatch_revision();
        self.metadata_sync_count = self.metadata_sync_count.wrapping_add(1);
    }

    pub fn len(&self) -> usize {
        self.ordered.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ordered.is_empty()
    }

    pub fn rebuild_count(&self) -> u64 {
        self.rebuild_count
    }

    pub fn metadata_sync_count(&self) -> u64 {
        self.metadata_sync_count
    }
}

impl Resource for ScriptDispatchIndex {}

pub(crate) fn ensure_dispatch_index(world: &mut World) -> bool {
    if world.get_resource::<ScriptTypeMap>().is_none() {
        world.remove_resource::<ScriptDispatchIndex>();
        return false;
    }
    if world.get_resource::<ScriptDispatchIndex>().is_none() {
        let index = ScriptDispatchIndex::rebuilt(world);
        world.insert_resource(index);
        return true;
    }
    let revision = world
        .get_resource::<ScriptTypeMap>()
        .expect("script type map checked above")
        .dispatch_revision();
    if world
        .resource::<ScriptDispatchIndex>()
        .observed_type_revision
        == revision
    {
        return true;
    }
    let mut index = world.remove_resource::<ScriptDispatchIndex>().unwrap();
    index.synchronize_metadata(world.resource::<ScriptTypeMap>());
    world.insert_resource(index);
    true
}

pub(crate) fn index_attached_script(
    world: &mut World,
    entity: Entity,
    component_id: ComponentTypeId,
    script_type_id: ScriptTypeId,
    slot: &ScriptSlot,
) {
    let Some(mut index) = world.remove_resource::<ScriptDispatchIndex>() else {
        return;
    };
    if let Some(type_map) = world.get_resource::<ScriptTypeMap>() {
        index.upsert(
            entity,
            component_id,
            script_type_id,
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
    index.refresh_phase_activity(world);
    world.insert_resource(index);
    true
}

pub(crate) fn remove_indexed_script(
    world: &mut World,
    entity: Entity,
    component_id: ComponentTypeId,
) {
    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
        index.remove(DispatchIndexKey {
            entity,
            component_id,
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
    component_id: ComponentTypeId,
    enabled: bool,
) {
    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
        index.set_enabled(
            DispatchIndexKey {
                entity,
                component_id,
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
        index
            .handles_for_entity(world, entity, enabled_only)
            .unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use std::alloc::Layout;

    use acacia_scripting_core::script_host::GCHandle;

    use super::*;

    const LAYOUT_FINGERPRINT: u64 = 0x2c9e_4971_a62f_8d10;

    fn register(
        map: &mut ScriptTypeMap,
        script_type_id: ScriptTypeId,
        component_id: ComponentTypeId,
        mask: CallbackMask,
    ) {
        map.register(
            script_type_id,
            format!("Script{}", script_type_id.0),
            LAYOUT_FINGERPRINT,
            mask,
            component_id,
        );
    }

    fn slot(entity: Entity, gc_handle: u64, mask: CallbackMask) -> ScriptSlot {
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let mut slot = ScriptSlot::new(GCHandle(gc_handle), entity_bits, mask);
        slot.started = 1;
        slot
    }

    #[test]
    fn metadata_revision_reorders_without_rebuilding() {
        let type_a = ScriptTypeId(1);
        let type_b = ScriptTypeId(2);
        let component_a = ComponentTypeId(100);
        let component_b = ComponentTypeId(200);
        let mut map = ScriptTypeMap::new();
        register(&mut map, type_a, component_a, CallbackMask::ALL);
        register(&mut map, type_b, component_b, CallbackMask::ALL);
        let entity_a = Entity::new(1, 1);
        let entity_b = Entity::new(2, 1);
        let mut index = ScriptDispatchIndex::empty(map.dispatch_revision());
        index.upsert(
            entity_b,
            component_b,
            type_b,
            &slot(entity_b, 20, CallbackMask::ALL),
            &map,
            true,
        );
        index.upsert(
            entity_a,
            component_a,
            type_a,
            &slot(entity_a, 10, CallbackMask::ALL),
            &map,
            true,
        );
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
            component_a,
            type_a,
            &slot(entity_a, 10, CallbackMask::ALL),
            &map,
            true,
        );
        index.synchronize_metadata(&map);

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
    fn enable_remove_and_entity_lookup_are_incremental() {
        let script_type = ScriptTypeId(3);
        let component = ComponentTypeId(300);
        let mut map = ScriptTypeMap::new();
        register(&mut map, script_type, component, CallbackMask::ALL);
        let mut world = World::new();
        world.component_registry_mut().register_by_id(
            component,
            Layout::new::<ScriptSlot>(),
            None,
            None,
            "IndexedLookupScript",
        );
        let entity = world.spawn();
        let script_slot = slot(entity, 30, CallbackMask::ALL);
        unsafe {
            world
                .add_component_by_id(
                    entity,
                    component,
                    (&script_slot as *const ScriptSlot).cast::<u8>(),
                    std::mem::size_of::<ScriptSlot>(),
                )
                .expect("script slot");
        }
        let mut index = ScriptDispatchIndex::empty(map.dispatch_revision());
        index.upsert(entity, component, script_type, &script_slot, &map, true);

        assert_eq!(
            index.handles_for_entity(&world, entity, true),
            Some(vec![30])
        );
        unsafe {
            let slot = world
                .get_component_ptr_mut_by_id(entity, component)
                .expect("script slot")
                .cast::<ScriptSlot>();
            (*slot).enabled = 0;
        }
        index.set_enabled(
            DispatchIndexKey {
                entity,
                component_id: component,
            },
            false,
        );
        assert_eq!(
            index.handles_for_entity(&world, entity, true),
            Some(Vec::new())
        );
        assert_eq!(
            index.handles_for_entity(&world, entity, false),
            Some(vec![30])
        );
        index.remove_entity(entity);
        assert!(index.is_empty());
        assert_eq!(index.handles_for_entity(&world, entity, false), None);
    }
}

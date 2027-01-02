use super::*;
use acacia_core::engine::EntityBits;
use acacia_script_fields::dynamic_script_fields::DynamicFieldValue;
use {crate::script_host::CallbackMask, acacia_script_fields::reference_table::GCHandle};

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

fn set_dynamic(store: &mut ManagedScriptStore, entity: Entity, script_type_id: ScriptTypeId, value: u8) {
    store
        .dynamic_fields_mut(entity)
        .expect("script entity has dynamic storage")
        .set(
            script_type_id.value(),
            "value".to_string(),
            DynamicFieldValue::binary(vec![value]),
        );
}

fn dynamic_value(store: &ManagedScriptStore, entity: Entity, script_type_id: ScriptTypeId) -> u8 {
    store
        .dynamic_fields(entity)
        .and_then(|fields| fields.get(script_type_id.value(), "value"))
        .and_then(|value| value.bytes.first())
        .copied()
        .expect("dynamic test value is present")
}

#[test]
fn insert_remove_and_iteration_preserve_entity_membership() {
    let entity = Entity::new(7, 2);
    let first = ScriptTypeId::from_raw_unchecked(10);
    let second = ScriptTypeId::from_raw_unchecked(20);
    let mut store = ManagedScriptStore::new();

    store.insert(entity, first, entry(entity, 1, &[1, 2]), 2).unwrap();
    store.insert(entity, second, entry(entity, 2, &[]), 0).unwrap();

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
    let type_id = ScriptTypeId::from_raw_unchecked(10);
    let mut store = ManagedScriptStore::new();
    assert_eq!(
        store.insert(entity, type_id, entry(entity, 1, &[1]), 2),
        Err(ManagedScriptStoreError::FixedFieldSizeMismatch { expected: 2, actual: 1 })
    );
    assert!(store.is_empty());
    store.insert(entity, type_id, entry(entity, 1, &[]), 0).unwrap();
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
    let first_type = ScriptTypeId::from_raw_unchecked(10);
    let second_type = ScriptTypeId::from_raw_unchecked(20);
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
    let script_type_id = ScriptTypeId::from_raw_unchecked(10);
    let mut store = ManagedScriptStore::new();

    store
        .insert(source, script_type_id, entry(source, 1, &[1, 2]), 2)
        .unwrap();
    let insertion_sequence = store.get(source, script_type_id).unwrap().insertion_sequence();
    let first_identity = store.get(source, script_type_id).unwrap().attachment_identity();
    assert_ne!(first_identity, 0);

    store.neutralize(source, script_type_id).unwrap();
    assert_eq!(store.get(source, script_type_id).unwrap().attachment_identity(), 0);

    let placeholder = ScriptSlot::new(GCHandle(0), 0, CallbackMask::ALL);
    assert_eq!(
        store.adopt_neutralized(source, script_type_id, placeholder, 2),
        Err(ManagedScriptStoreError::ZeroHandle)
    );
    assert_eq!(store.get(source, script_type_id).unwrap().attachment_identity(), 0);

    let replacement = ScriptSlot::new(GCHandle(2), 0, CallbackMask::ALL);
    assert!(store.adopt_neutralized(source, script_type_id, replacement, 2).unwrap());
    assert_eq!(
        store.get(source, script_type_id).unwrap().insertion_sequence(),
        insertion_sequence
    );
    let second_identity = store.get(source, script_type_id).unwrap().attachment_identity();
    assert_ne!(second_identity, 0);
    assert_ne!(second_identity, first_identity);

    store.clone_entity_storage(source, cloned);
    let cloned_entry = store.get(cloned, script_type_id).unwrap();
    assert_eq!(cloned_entry.slot().gc_handle, 0);
    assert_eq!(cloned_entry.attachment_identity(), 0);

    let cloned_slot = ScriptSlot::new(GCHandle(3), 0, CallbackMask::ALL);
    assert!(store.adopt_neutralized(cloned, script_type_id, cloned_slot, 2).unwrap());
    let cloned_identity = store.get(cloned, script_type_id).unwrap().attachment_identity();
    assert_ne!(cloned_identity, 0);
    assert_ne!(cloned_identity, second_identity);

    let removed = store.remove(source, script_type_id).unwrap();
    store.insert(source, script_type_id, removed, 2).unwrap();
    let reattached_identity = store.get(source, script_type_id).unwrap().attachment_identity();
    assert_ne!(reattached_identity, 0);
    assert_ne!(reattached_identity, second_identity);
    assert_ne!(reattached_identity, cloned_identity);
}

#[test]
fn reload_reconciliation_preserves_original_mutations_and_drops_new_storage() {
    let entity = Entity::new(1, 1);
    let added_entity = Entity::new(2, 1);
    let script_type_id = ScriptTypeId::from_raw_unchecked(10);
    let added_type_id = ScriptTypeId::from_raw_unchecked(20);
    let mut store = ManagedScriptStore::new();
    store
        .insert(entity, script_type_id, entry(entity, 11, &[1]), 1)
        .unwrap();
    set_dynamic(&mut store, entity, script_type_id, 1);
    let snapshot = store.clone();

    store.get_mut(entity, script_type_id).unwrap().fixed_fields_mut()[0] = 2;
    set_dynamic(&mut store, entity, script_type_id, 2);
    store
        .insert(added_entity, added_type_id, entry(added_entity, 22, &[9]), 1)
        .unwrap();
    let added_identity = store.get(added_entity, added_type_id).unwrap().attachment_identity();
    let revisions_before = store.revisions();

    store.reconcile_reload_snapshot(&snapshot);

    let original = store.get(entity, script_type_id).unwrap();
    assert_eq!(original.slot().gc_handle, 0);
    assert_eq!(original.fixed_fields(), &[2]);
    assert_eq!(dynamic_value(&store, entity, script_type_id), 2);
    assert!(!store.contains(added_entity, added_type_id));
    assert_eq!(store.len(), 1);
    let revisions_after = store.revisions();
    assert_eq!(revisions_after.instance(), revisions_before.instance());
    assert_ne!(revisions_after.topology(), revisions_before.topology());
    assert_eq!(revisions_after.dispatch_state(), revisions_before.dispatch_state());

    assert!(
        store
            .adopt_neutralized(
                entity,
                script_type_id,
                ScriptSlot::new(GCHandle(33), 0, CallbackMask::ALL),
                1,
            )
            .unwrap()
    );
    assert_ne!(
        store.get(entity, script_type_id).unwrap().attachment_identity(),
        added_identity
    );
}

#[test]
fn reload_reconciliation_restores_missing_and_replaced_originals() {
    let replaced_entity = Entity::new(1, 1);
    let missing_entity = Entity::new(2, 1);
    let script_type_id = ScriptTypeId::from_raw_unchecked(10);
    let mut store = ManagedScriptStore::new();
    for (entity, fixed, dynamic) in [(replaced_entity, 1, 3), (missing_entity, 2, 4)] {
        store
            .insert(entity, script_type_id, entry(entity, u64::from(fixed), &[fixed]), 1)
            .unwrap();
        set_dynamic(&mut store, entity, script_type_id, dynamic);
    }
    let snapshot = store.clone();

    store.remove(replaced_entity, script_type_id).unwrap();
    store
        .insert(replaced_entity, script_type_id, entry(replaced_entity, 99, &[9]), 1)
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
    assert!(
        store
            .adopt_neutralized(
                replaced_entity,
                script_type_id,
                ScriptSlot::new(GCHandle(100), 0, CallbackMask::ALL),
                1,
            )
            .unwrap()
    );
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
    let script_type_id = ScriptTypeId::from_raw_unchecked(10);
    let mut store = ManagedScriptStore::new();
    store.insert(entity, script_type_id, entry(entity, 0, &[1]), 1).unwrap();
    let snapshot = store.clone();

    store.remove(entity, script_type_id).unwrap();
    store.insert(entity, script_type_id, entry(entity, 0, &[9]), 1).unwrap();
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
        let script_type_id = ScriptTypeId::from_raw_unchecked(index as u64 + 1);
        store
            .insert(entity, script_type_id, entry(entity, index as u64 + 1, &[]), 0)
            .unwrap();
    }
    assert_bounded(&store, entity);

    for index in (0..ENTRY_COUNT).step_by(2) {
        assert!(
            store
                .remove(entity, ScriptTypeId::from_raw_unchecked(index as u64 + 1))
                .is_some()
        );
        assert_bounded(&store, entity);
    }

    let retained = (1..ENTRY_COUNT)
        .step_by(2)
        .map(|index| ScriptTypeId::from_raw_unchecked(index as u64 + 1))
        .collect::<Vec<_>>();
    assert_eq!(
        store
            .scripts_for_entity(entity)
            .map(|(script_type_id, _)| script_type_id)
            .collect::<Vec<_>>(),
        retained
    );

    for index in (0..ENTRY_COUNT).step_by(2) {
        let script_type_id = ScriptTypeId::from_raw_unchecked(index as u64 + 1);
        store
            .insert(entity, script_type_id, entry(entity, index as u64 + 1, &[]), 0)
            .unwrap();
        assert_bounded(&store, entity);
    }

    let expected = retained
        .into_iter()
        .chain(
            (0..ENTRY_COUNT)
                .step_by(2)
                .map(|index| ScriptTypeId::from_raw_unchecked(index as u64 + 1)),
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

#[test]
fn dispatch_state_revision_tracks_only_cached_lifecycle_state_changes() {
    let entity = Entity::new(9, 1);
    let script_type_id = ScriptTypeId::from_raw_unchecked(90);
    let mut store = ManagedScriptStore::new();
    store
        .insert(entity, script_type_id, entry(entity, 90, &[1]), 1)
        .unwrap();
    let topology_revision = store.topology_revision();
    let attachment_identity = store.get(entity, script_type_id).unwrap().attachment_identity();
    assert_eq!(store.dispatch_state_revision(), 0);

    store.get_mut(entity, script_type_id).unwrap().fixed_fields_mut()[0] = 2;
    store.set_lifecycle_active(entity, script_type_id, false);
    assert_eq!(store.topology_revision(), topology_revision);
    assert_eq!(store.dispatch_state_revision(), 0);

    assert!(!store.mark_started(entity, script_type_id, attachment_identity + 1));
    assert_eq!(store.dispatch_state_revision(), 0);
    assert!(store.mark_started(entity, script_type_id, attachment_identity));
    let started_revision = store.dispatch_state_revision();
    assert_ne!(started_revision, 0);
    assert!(!store.mark_started(entity, script_type_id, attachment_identity));
    assert_eq!(store.dispatch_state_revision(), started_revision);
    assert_eq!(store.topology_revision(), topology_revision);
}

#[test]
fn attachment_replacement_advances_topology_without_aliasing_identity() {
    let entity = Entity::new(10, 1);
    let script_type_id = ScriptTypeId::from_raw_unchecked(100);
    let mut store = ManagedScriptStore::new();
    store
        .insert(entity, script_type_id, entry(entity, 100, &[]), 0)
        .unwrap();
    let original_identity = store.get(entity, script_type_id).unwrap().attachment_identity();
    let inserted_revision = store.topology_revision();

    store.neutralize(entity, script_type_id).unwrap();
    let neutral_revision = store.topology_revision();
    assert_ne!(neutral_revision, inserted_revision);
    assert!(
        store
            .adopt_neutralized(entity, script_type_id, *entry(entity, 200, &[]).slot(), 0,)
            .unwrap()
    );

    let replacement = store.get(entity, script_type_id).unwrap();
    assert_eq!(replacement.slot().gc_handle, 200);
    assert_ne!(replacement.attachment_identity(), original_identity);
    assert_ne!(store.topology_revision(), neutral_revision);
}

#[test]
fn entities_and_script_types_that_differ_in_few_bits_stay_apart_and_in_insertion_order() {
    let entities = [
        Entity::new(0, 1),
        Entity::new(1, 1),
        Entity::new(1, 2),
        Entity::new(1 << 16, 1),
        Entity::new(u32::MAX, u32::MAX),
    ];
    let script_types = [1, 2, 1 << 32, 1 << 63, u64::MAX].map(ScriptTypeId::from_raw_unchecked);
    let mut store = ManagedScriptStore::new();
    let mut expected = Vec::new();
    for script_type_id in script_types {
        for entity in entities {
            let handle = expected.len() as u64 + 1;
            store
                .insert(entity, script_type_id, entry(entity, handle, &[]), 0)
                .unwrap();
            expected.push((entity, script_type_id, handle));
        }
    }

    let listed = store
        .iter()
        .map(|(entity, script_type_id, entry)| (entity, script_type_id, entry.slot().gc_handle))
        .collect::<Vec<_>>();
    assert_eq!(listed, expected);
    for &(entity, script_type_id, handle) in &expected {
        assert_eq!(store.get(entity, script_type_id).unwrap().slot().gc_handle, handle);
    }
    for entity in entities {
        let listed = store
            .scripts_for_entity(entity)
            .map(|(script_type_id, _)| script_type_id)
            .collect::<Vec<_>>();
        assert_eq!(listed, script_types);
    }
    let removed = store
        .remove_entity(entities[2])
        .into_iter()
        .map(|(script_type_id, _)| script_type_id)
        .collect::<Vec<_>>();
    assert_eq!(removed, script_types);
    assert_eq!(store.len(), expected.len() - script_types.len());
    assert!(!store.contains(entities[2], script_types[0]));
    assert!(store.contains(entities[1], script_types[0]));
}

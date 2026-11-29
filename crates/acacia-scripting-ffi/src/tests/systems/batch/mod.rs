use acacia_ecs::Disabled;
use acacia_script_fields::fixed_field_blob::current_fixed_field_blob_generation;
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::{ManagedScriptEntry, ScriptTypeMap};
use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::ScriptTypeId,
};

use super::*;
use crate::systems::index::{ensure_dispatch_index, index_attached_script};

#[test]
fn marking_started_skips_same_key_replacement_attachment() {
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    let entity = world.spawn();
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let script_type_id = ScriptTypeId(1);
    let mask = CallbackMask(CallbackMask::CB_START);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        script_type_id,
        "Game.Script".to_string(),
        0x7259_7cc5_c88d_4883,
        mask,
    );
    world.insert_resource(script_types);

    let original_slot = ScriptSlot::new(GCHandle(11), entity_bits, mask);
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(original_slot, Vec::new()),
            0,
        )
        .unwrap();
    world.insert_resource(store);
    acacia_scripting_core::managed_component::attach(&mut world, entity, script_type_id, true);
    assert!(ensure_dispatch_index(&mut world));

    let mut phase_entries = Vec::new();
    let mut started = Vec::new();
    build_update_batch(
        &world.resource::<ScriptDispatchIndex>(),
        &mut phase_entries,
        &mut started,
    );
    assert_eq!(started.len(), 1);

    let replacement_slot = ScriptSlot::new(GCHandle(22), entity_bits, mask);
    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    let store = world.resource_mut::<ManagedScriptStore>();
    store.remove(entity, script_type_id).unwrap();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(replacement_slot, Vec::new()),
            0,
        )
        .unwrap();
    index_attached_script(&mut world, entity, script_type_id, revisions_before);

    mark_started(&mut world, &started);
    assert!(ensure_dispatch_index(&mut world));

    assert!(
        !world
            .resource::<ManagedScriptStore>()
            .get(entity, script_type_id)
            .unwrap()
            .slot()
            .is_started()
    );
    assert_eq!(
        world
            .resource::<ScriptDispatchIndex>()
            .ordered()
            .next()
            .unwrap()
            .started,
        0
    );
}

#[test]
fn update_batch_entries_carry_the_fixed_field_blob() {
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    let entity = world.spawn();
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let script_type_id = ScriptTypeId(1);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        script_type_id,
        "Game.Script".to_string(),
        0x7259_7cc5_c88d_4883,
        mask,
    );
    world.insert_resource(script_types);
    let slot = ScriptSlot::new(GCHandle(11), entity_bits, mask);
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, vec![1, 2, 3, 4]),
            4,
        )
        .unwrap();
    world.insert_resource(store);
    acacia_scripting_core::managed_component::attach(&mut world, entity, script_type_id, true);
    assert!(ensure_dispatch_index(&mut world));

    let mut phase_entries = Vec::new();
    let mut started = Vec::new();
    build_update_batch(
        &world.resource::<ScriptDispatchIndex>(),
        &mut phase_entries,
        &mut started,
    );

    let address = world
        .resource::<ManagedScriptStore>()
        .get(entity, script_type_id)
        .unwrap()
        .fixed_fields_address() as u64;
    assert_eq!(phase_entries.len(), 1);
    let blob = phase_entries[0].fixed_blob;
    assert_eq!(blob.address, address);
    assert_eq!(blob.len, 4);
    assert_ne!(blob.generation, 0);

    // Freeing any other blob moves the generation; the next dispatch carries the
    // same address under the new generation.
    drop(ManagedScriptEntry::new(slot, vec![0]));
    let moved = current_fixed_field_blob_generation();
    assert!(moved > blob.generation);
    assert!(ensure_dispatch_index(&mut world));
    build_update_batch(
        &world.resource::<ScriptDispatchIndex>(),
        &mut phase_entries,
        &mut started,
    );
    let refreshed = phase_entries[0].fixed_blob;
    assert_eq!((refreshed.address, refreshed.len), (address, 4));
    assert!(refreshed.generation >= moved);

    // A replacement attachment carries its own blob, never the freed one.
    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    let store = world.resource_mut::<ManagedScriptStore>();
    store.remove(entity, script_type_id).unwrap();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(ScriptSlot::new(GCHandle(22), entity_bits, mask), vec![0; 4]),
            4,
        )
        .unwrap();
    index_attached_script(&mut world, entity, script_type_id, revisions_before);
    assert!(ensure_dispatch_index(&mut world));
    build_update_batch(
        &world.resource::<ScriptDispatchIndex>(),
        &mut phase_entries,
        &mut started,
    );
    let replacement = world
        .resource::<ManagedScriptStore>()
        .get(entity, script_type_id)
        .unwrap()
        .fixed_fields_address() as u64;
    assert_eq!(phase_entries[0].gc_handle, 22);
    assert_eq!(phase_entries[0].fixed_blob.address, replacement);
}

use acacia_ecs::world::World;
use acacia_script_fields::ScriptReferenceFieldRegistry;
use acacia_script_fields::field_map::FieldMapResource;
use acacia_scripting_core::ManagedScriptStore;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_packet::ScriptStorageEpoch;
use acacia_scripting_core::script_type_map::ScriptTypeMap;

use crate::test_harness::{
    attach_script_slot, insert_script_field_metadata, install_fixture_world, managed_script_type_id,
    register_script_type, retain_core_ffi_exports,
};

#[test]
fn managed_script_type_id_matches_xxh64_seed_zero() {
    let name = "ScriptTestAssembly.PlayerMover";
    assert_eq!(
        managed_script_type_id(name).value(),
        xxhash_rust::xxh64::xxh64(name.as_bytes(), 0)
    );
}

#[test]
fn install_fixture_world_sets_resources_and_registers_script_slots() {
    retain_core_ffi_exports();

    let mut world = World::new();
    install_fixture_world(&mut world, ScriptDispatcher::new());
    assert!(world.get_resource::<ScriptDispatcher>().is_some());
    assert!(world.get_resource::<ScriptStorageEpoch>().is_some());
    assert!(world.get_resource::<ManagedScriptStore>().is_some());
    assert!(world.get_resource::<ScriptTypeMap>().is_some());

    insert_script_field_metadata(&mut world, FieldMapResource::from_entries(Vec::new()));
    assert!(world.get_resource::<FieldMapResource>().is_some());
    assert!(world.get_resource::<ScriptReferenceFieldRegistry>().is_some());

    let entity = world.spawn();
    let tid = managed_script_type_id("ScriptTestAssembly.UnitProbe");
    register_script_type(&mut world, tid, "UnitProbe", CallbackMask::ALL);
    attach_script_slot(&mut world, entity, tid, 42, CallbackMask::ALL, true, true);

    let store = world.resource::<ManagedScriptStore>();
    let entry = store.get(entity, tid).expect("attached script slot");
    assert_eq!(entry.slot().gc_handle, 42);
    assert_eq!(entry.slot().started, 1);
}

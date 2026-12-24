use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};

use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore};
use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};

use crate::managed_scripts::play::ManagedScriptRetrySnapshot;
use crate::managed_scripts::play::cleanup::{finish_initialized_managed_setup, finish_terminal_reload_stage};

use super::{entity_bits, rollback_test_reload};

#[test]
fn initialized_setup_panic_runs_cleanup_before_resuming() {
    let cleaned = Cell::new(false);
    let setup = catch_unwind(AssertUnwindSafe(
        || -> Result<(), acacia_script_cs::hosting::runtime::ScriptingError> { panic!("setup panic") },
    ));

    let resumed = catch_unwind(AssertUnwindSafe(|| {
        finish_initialized_managed_setup(setup, || {
            cleaned.set(true);
            Ok(())
        })
    }));
    assert!(resumed.is_err());
    assert!(cleaned.get());
}

#[test]
fn reload_reference_drain_panic_runs_terminal_cleanup_before_resuming() {
    let snapshot_cleared = Cell::new(false);
    let cleaned = Cell::new(false);
    let stage = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
        panic!("reference retirement dispatch panic")
    }));

    let resumed = catch_unwind(AssertUnwindSafe(|| {
        finish_terminal_reload_stage(
            stage,
            || snapshot_cleared.set(true),
            || -> Result<(), String> {
                cleaned.set(true);
                Ok(())
            },
            |error, cleanup| format!("{error}; managed play cleanup also failed: {cleanup}"),
        )
    }));
    assert!(resumed.is_err());
    assert!(snapshot_cleared.get());
    assert!(cleaned.get());
}

#[test]
fn terminal_detach_failure_runs_retry_cleanup() {
    let mut world = acacia_ecs::World::new();
    world.insert_resource(ManagedScriptStore::new());
    world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
    let initial_epoch = world
        .resource::<acacia_scripting_core::script_packet::ScriptStorageEpoch>()
        .get();
    let retry_snapshot = ManagedScriptRetrySnapshot::capture(&world);
    let mut attempted = Vec::new();

    let stage = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
        for intent in [1, 2, 3] {
            attempted.push(intent);
            if intent == 2 {
                return Err("packet owner cleanup failed".to_string());
            }
        }
        Ok(())
    }));
    let error = finish_terminal_reload_stage(
        stage,
        || {},
        || rollback_test_reload(&mut world, &retry_snapshot),
        |error, cleanup| format!("{error}; managed play cleanup also failed: {cleanup}"),
    )
    .expect_err("later detach failure must propagate");

    assert_eq!(error, "packet owner cleanup failed");
    assert_eq!(attempted, [1, 2]);
    assert_ne!(
        world
            .resource::<acacia_scripting_core::script_packet::ScriptStorageEpoch>()
            .get(),
        initial_epoch
    );
}

#[test]
fn failed_reload_neutralizes_initial_handles_and_removes_new_attachments() {
    let mut world = acacia_ecs::World::new();
    let live_entity = world.spawn();
    let placeholder_entity = world.spawn();
    let added_entity = world.spawn();
    let live_type = ScriptTypeId::from_raw_unchecked(1);
    let placeholder_type = ScriptTypeId::from_raw_unchecked(2);
    let added_type = ScriptTypeId::from_raw_unchecked(3);
    let mut store = ManagedScriptStore::new();
    for (entity, script_type_id, handle) in [(live_entity, live_type, 11), (placeholder_entity, placeholder_type, 0)] {
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(handle), entity_bits(entity), CallbackMask::NONE),
                    Vec::new(),
                ),
                0,
            )
            .unwrap();
    }
    world.insert_resource(store);
    world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
    let initial_epoch = world
        .resource::<acacia_scripting_core::script_packet::ScriptStorageEpoch>()
        .get();
    let retry_snapshot = ManagedScriptRetrySnapshot::capture(&world);
    let stage = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
        world
            .resource_mut::<ManagedScriptStore>()
            .insert(
                added_entity,
                added_type,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(33), entity_bits(added_entity), CallbackMask::NONE),
                    Vec::new(),
                ),
                0,
            )
            .unwrap();
        acacia_scripting_core::managed_component::attach(&mut world, added_entity, added_type, true);
        Err("late detach failure".to_string())
    }));
    let error = finish_terminal_reload_stage(
        stage,
        || {},
        || rollback_test_reload(&mut world, &retry_snapshot),
        |error, cleanup| format!("{error}; managed play cleanup also failed: {cleanup}"),
    )
    .expect_err("late reload detach failure must propagate");

    assert_eq!(error, "late detach failure");
    let store = world.resource::<ManagedScriptStore>();
    assert_eq!(store.get(live_entity, live_type).unwrap().slot().gc_handle, 0);
    assert!(store.contains(placeholder_entity, placeholder_type));
    assert!(!store.contains(added_entity, added_type));
    assert_ne!(
        world
            .resource::<acacia_scripting_core::script_packet::ScriptStorageEpoch>()
            .get(),
        initial_epoch
    );
}

#[test]
fn failed_reload_restores_original_after_same_key_replacement() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let script_type_id = ScriptTypeId::from_raw_unchecked(1);
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE),
                vec![7],
            ),
            1,
        )
        .unwrap();
    world.insert_resource(store);
    let retry_snapshot = ManagedScriptRetrySnapshot::capture(&world);
    let stage = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
        let mut store = world.resource_mut::<ManagedScriptStore>();
        store.remove(entity, script_type_id).unwrap();
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(22), entity_bits(entity), CallbackMask::NONE),
                    vec![9],
                ),
                1,
            )
            .unwrap();
        Err("replacement callback failed".to_string())
    }));
    let error = finish_terminal_reload_stage(
        stage,
        || {},
        || rollback_test_reload(&mut world, &retry_snapshot),
        |error, cleanup| format!("{error}; managed play cleanup also failed: {cleanup}"),
    )
    .expect_err("same-key replacement failure must propagate");

    assert_eq!(error, "replacement callback failed");
    let store = world.resource::<ManagedScriptStore>();
    let original = store.get(entity, script_type_id).unwrap();
    assert_eq!(original.slot().gc_handle, 0);
    assert_eq!(original.fixed_fields(), &[7]);
}

#[test]
fn failed_reload_does_not_restore_storage_for_despawned_entity() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let script_type_id = ScriptTypeId::from_raw_unchecked(1);
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    world.insert_resource(store);
    let retry_snapshot = ManagedScriptRetrySnapshot::capture(&world);
    let stage = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
        assert!(world.despawn(entity));
        Err("despawn callback failed".to_string())
    }));
    let error = finish_terminal_reload_stage(
        stage,
        || {},
        || rollback_test_reload(&mut world, &retry_snapshot),
        |error, cleanup| format!("{error}; managed play cleanup also failed: {cleanup}"),
    )
    .expect_err("despawn callback failure must propagate");

    assert_eq!(error, "despawn callback failed");
    assert!(!world.is_alive(entity));
    assert!(!world.resource::<ManagedScriptStore>().contains(entity, script_type_id));
}

#[test]
fn reload_detach_panic_restores_neutralized_retry_storage() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let script_type_id = ScriptTypeId::from_raw_unchecked(1);
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(11), entity_bits(entity), CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    world.insert_resource(store);
    world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
    let retry_snapshot = ManagedScriptRetrySnapshot::capture(&world);
    let stage = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
        panic!("managed detach panic")
    }));
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = finish_terminal_reload_stage(
            stage,
            || {},
            || rollback_test_reload(&mut world, &retry_snapshot),
            |error, cleanup| format!("{error}; managed play cleanup also failed: {cleanup}"),
        );
    }));

    assert!(panic.is_err());
    let store = world.resource::<ManagedScriptStore>();
    let restored = store.get(entity, script_type_id).expect("retry storage");
    assert_eq!(restored.slot().gc_handle, 0);
}

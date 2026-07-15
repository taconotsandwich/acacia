use std::cell::Cell;

use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore};

use crate::managed_scripts::play::cleanup::{
    finish_initialized_managed_setup, finish_terminal_reload_stage, run_detach_attempts,
    ManagedPlayExitCleanup,
};

use super::{entity_bits, exit_calls, fake_exit, reset_exit_calls};

#[test]
fn initialized_setup_panic_runs_cleanup_before_resuming() {
    let cleaned = Cell::new(false);
    let setup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || -> Result<(), acacia_scripting::hosting::runtime::ScriptingError> {
            panic!("setup panic")
        },
    ));

    let resumed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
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
    let stage = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), String> {
        panic!("reference retirement dispatch panic")
    }));

    let resumed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        finish_terminal_reload_stage(
            stage,
            || snapshot_cleared.set(true),
            || {
                cleaned.set(true);
                Ok(())
            },
        )
    }));

    assert!(resumed.is_err());
    assert!(snapshot_cleared.get());
    assert!(cleaned.get());
}

#[test]
fn detach_attempts_exit_once_after_later_failure() {
    reset_exit_calls();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(ManagedScriptStore::new());
    world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
    let initial_epoch = world
        .resource::<acacia_scripting_core::script_packet::ScriptStorageEpoch>()
        .get();
    let mut attempted = Vec::new();

    let error = run_detach_attempts(
        &mut world as *mut _,
        ManagedPlayExitCleanup::RemoveAllStorage,
        &[1, 2, 3],
        Some(fake_exit),
        |_, intent| {
            attempted.push(*intent);
            if *intent == 2 {
                return Err("packet owner cleanup failed".to_string());
            }
            Ok(())
        },
    )
    .expect_err("later detach failure must propagate");

    assert_eq!(error, "packet owner cleanup failed");
    assert_eq!(attempted, [1, 2, 3]);
    assert_ne!(
        world
            .resource::<acacia_scripting_core::script_packet::ScriptStorageEpoch>()
            .get(),
        initial_epoch
    );
    assert_eq!(exit_calls(), 1);
}

#[test]
fn failed_reload_exit_neutralizes_initial_handles_and_removes_new_attachments() {
    reset_exit_calls();
    let mut world = acacia_ecs::World::new();
    let live_entity = world.spawn();
    let placeholder_entity = world.spawn();
    let added_entity = world.spawn();
    let live_type = ScriptTypeId(1);
    let placeholder_type = ScriptTypeId(2);
    let added_type = ScriptTypeId(3);
    let mut store = ManagedScriptStore::new();
    for (entity, script_type_id, handle) in [
        (live_entity, live_type, 11),
        (placeholder_entity, placeholder_type, 0),
    ] {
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
    let cleanup = ManagedPlayExitCleanup::preserve_initial_storage(&world);
    let world_ptr = &mut world as *mut acacia_ecs::World;

    let error = run_detach_attempts(
        world_ptr,
        cleanup,
        &[1, 2],
        Some(fake_exit),
        |world, attempt| {
            if *attempt == 1 {
                unsafe { &mut *world }
                    .resource_mut::<ManagedScriptStore>()
                    .insert(
                        added_entity,
                        added_type,
                        ManagedScriptEntry::new(
                            ScriptSlot::new(
                                GCHandle(33),
                                entity_bits(added_entity),
                                CallbackMask::NONE,
                            ),
                            Vec::new(),
                        ),
                        0,
                    )
                    .unwrap();
                return Ok(());
            }
            Err("late detach failure".to_string())
        },
    )
    .expect_err("late reload detach failure must propagate");

    assert_eq!(error, "late detach failure");
    let store = world.resource::<ManagedScriptStore>();
    assert_eq!(
        store.get(live_entity, live_type).unwrap().slot().gc_handle,
        0
    );
    assert!(store.contains(placeholder_entity, placeholder_type));
    assert!(!store.contains(added_entity, added_type));
    assert_ne!(
        world
            .resource::<acacia_scripting_core::script_packet::ScriptStorageEpoch>()
            .get(),
        initial_epoch
    );
    assert_eq!(exit_calls(), 1);
}

#[test]
fn failed_reload_exit_restores_original_after_same_key_replacement() {
    reset_exit_calls();
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let script_type_id = ScriptTypeId(1);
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
    let cleanup = ManagedPlayExitCleanup::preserve_initial_storage(&world);
    let world_ptr = &mut world as *mut acacia_ecs::World;

    let error = run_detach_attempts(world_ptr, cleanup, &[1], Some(fake_exit), |world, _| {
        let store = unsafe { &mut *world }.resource_mut::<ManagedScriptStore>();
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
    })
    .expect_err("same-key replacement failure must propagate");

    assert_eq!(error, "replacement callback failed");
    let original = world
        .resource::<ManagedScriptStore>()
        .get(entity, script_type_id)
        .unwrap();
    assert_eq!(original.slot().gc_handle, 0);
    assert_eq!(original.fixed_fields(), &[7]);
    assert_eq!(exit_calls(), 1);
}

#[test]
fn failed_reload_exit_does_not_restore_storage_for_despawned_entity() {
    reset_exit_calls();
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let script_type_id = ScriptTypeId(1);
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
    let cleanup = ManagedPlayExitCleanup::preserve_initial_storage(&world);
    let world_ptr = &mut world as *mut acacia_ecs::World;

    let error = run_detach_attempts(world_ptr, cleanup, &[1], Some(fake_exit), |world, _| {
        assert!(unsafe { &mut *world }.despawn(entity));
        Err("despawn callback failed".to_string())
    })
    .expect_err("despawn callback failure must propagate");

    assert_eq!(error, "despawn callback failed");
    assert!(!world.is_alive(entity));
    assert!(!world
        .resource::<ManagedScriptStore>()
        .contains(entity, script_type_id));
    assert_eq!(exit_calls(), 1);
}

#[test]
fn detach_panic_cleans_native_storage_before_managed_exit() {
    reset_exit_calls();
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let script_type_id = ScriptTypeId(1);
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
    let world_ptr = &mut world as *mut acacia_ecs::World;

    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = run_detach_attempts(
            world_ptr,
            ManagedPlayExitCleanup::RemoveAllStorage,
            &[1],
            Some(fake_exit),
            |_, _| panic!("managed detach panic"),
        );
    }));

    assert!(panic.is_err());
    assert!(world.resource::<ManagedScriptStore>().is_empty());
    assert_eq!(exit_calls(), 1);
}

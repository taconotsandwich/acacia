use std::cell::Cell;

use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore, ScriptTypeMap};

use crate::managed_scripts::play::session::{
    ManagedPlaySessionOwner, ManagedWebRuntimeResource, activate_managed_play_generation,
    begin_managed_play_session, invoke_managed_play_administration,
};
use crate::managed_scripts::play::{
    ManagedScriptRetrySnapshot, cleanup_loaded_managed_play_setup, teardown_managed_play,
};

use super::{entity_bits, install_test_dispatch};

thread_local! {
    static GENERATION_BEGIN_CALLS: Cell<usize> = const { Cell::new(0) };
    static GENERATION_BEGIN_STATUS: Cell<i32> = const { Cell::new(0) };
    static GENERATION_BEGIN_EXIT_CALLS: Cell<usize> = const { Cell::new(0) };
    static GENERATION_BEGIN_EXIT_STATUS: Cell<i32> = const { Cell::new(0) };
    static GENERATION_EXIT_CALLS: Cell<usize> = const { Cell::new(0) };
    static GENERATION_EXIT_STATUS: Cell<i32> = const { Cell::new(0) };
}

unsafe extern "C" fn generation_test_enter(
    _buf_ptr: *const u8,
    _buf_len: i32,
    _out_buf_ptr: *mut *mut u8,
    _out_buf_len: *mut i32,
) -> i32 {
    0
}

unsafe extern "C" fn generation_test_begin() -> i32 {
    GENERATION_BEGIN_CALLS.with(|calls| calls.set(calls.get() + 1));
    GENERATION_BEGIN_STATUS.with(Cell::get)
}

unsafe extern "C" fn generation_test_begin_exit() -> i32 {
    GENERATION_BEGIN_EXIT_CALLS.with(|calls| calls.set(calls.get() + 1));
    GENERATION_BEGIN_EXIT_STATUS.with(Cell::get)
}

unsafe extern "C" fn generation_test_exit() -> i32 {
    GENERATION_EXIT_CALLS.with(|calls| calls.set(calls.get() + 1));
    GENERATION_EXIT_STATUS.with(Cell::get)
}

unsafe extern "C" fn generation_test_free(_ptr: *mut u8) {}

fn reset_generation_test_callbacks() {
    GENERATION_BEGIN_CALLS.with(|calls| calls.set(0));
    GENERATION_BEGIN_STATUS.with(|status| status.set(0));
    GENERATION_BEGIN_EXIT_CALLS.with(|calls| calls.set(0));
    GENERATION_BEGIN_EXIT_STATUS.with(|status| status.set(0));
    GENERATION_EXIT_CALLS.with(|calls| calls.set(0));
    GENERATION_EXIT_STATUS.with(|status| status.set(0));
}

fn prepare_test_generation(world: &mut acacia_ecs::World) -> u64 {
    let owner = begin_managed_play_session().expect("begin managed play test generation");
    world.insert_resource(ManagedPlaySessionOwner(owner));
    world.insert_resource(ManagedWebRuntimeResource);
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: generation_test_enter,
        begin_generation: generation_test_begin,
        begin_exit: generation_test_begin_exit,
        exit: generation_test_exit,
        free: generation_test_free,
    });
    if world.get_resource::<ManagedScriptStore>().is_none() {
        world.insert_resource(ManagedScriptStore::new());
    }
    world.insert_resource(acacia_script_cs::systems::ScriptDispatchIndex::empty(0));
    install_test_dispatch(world);
    owner
}

fn activate_prepared_test_generation(world: &mut acacia_ecs::World) -> Result<(), String> {
    let world_ptr = world as *mut acacia_ecs::World;
    let world_guard = acacia_script_cs::ffi::world_ptr::enter_world_ptr(world_ptr)
        .expect("enter test generation world context");
    let activation = activate_managed_play_generation(world);
    drop(world_guard);
    activation
}

fn start_test_generation(world: &mut acacia_ecs::World) -> u64 {
    let owner = prepare_test_generation(world);
    activate_prepared_test_generation(world).expect("activate managed play test generation");
    owner
}

fn register_generation_test_script(world: &mut acacia_ecs::World, script_type_id: ScriptTypeId) {
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        script_type_id,
        "Game.GenerationScript".to_string(),
        0x889b_f4eb_3dbf_c7f3,
        CallbackMask::NONE,
    );
    world.insert_resource(script_types);
}

fn attach_generation_test_script(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    gc_handle: u64,
) -> u64 {
    let world_ptr = world as *mut acacia_ecs::World;
    let world_guard = acacia_script_cs::ffi::world_ptr::enter_world_ptr(world_ptr)
        .expect("enter generation attach world context");
    let status = acacia_script_cs::ffi::script::acacia_script_attach(
        acacia_script_cs::types::FfiEntity(entity_bits(entity)),
        acacia_script_cs::types::FfiScriptTypeId(script_type_id.0),
        acacia_script_cs::types::FfiGCHandle(gc_handle),
    );
    drop(world_guard);
    assert_eq!(status, acacia_script_cs::StatusCode::Ok);
    world
        .resource::<ManagedScriptStore>()
        .get(entity, script_type_id)
        .expect("attached generation test script")
        .attachment_identity()
}

unsafe extern "C" fn world_context_probe() -> i32 {
    i32::from(acacia_script_cs::ffi::world_ptr::has_active_world_ptr())
}

#[test]
fn managed_play_administration_owns_world_context_for_the_operation() {
    let mut world = acacia_ecs::World::new();
    let world_ptr = &mut world as *mut acacia_ecs::World;

    assert!(!acacia_script_cs::ffi::world_ptr::has_active_world_ptr());
    assert_eq!(
        invoke_managed_play_administration(&mut world, world_context_probe)
            .expect("invoke managed play administration"),
        1
    );
    assert!(!acacia_script_cs::ffi::world_ptr::has_active_world_ptr());
    assert!(!acacia_script_cs::ffi::world_ptr::is_active_world_ptr(
        world_ptr
    ));
}

#[test]
fn managed_play_administration_rejects_reentrant_world_context() {
    let mut world = acacia_ecs::World::new();
    let world_ptr = &mut world as *mut acacia_ecs::World;
    let ambient = acacia_script_cs::ffi::world_ptr::enter_world_ptr(world_ptr)
        .expect("enter ambient world context");

    assert_eq!(
        invoke_managed_play_administration(&mut world, world_context_probe),
        Err("managed play administration could not enter the world context".to_string())
    );
    assert!(acacia_script_cs::ffi::world_ptr::is_active_world_ptr(
        world_ptr
    ));
    drop(ambient);
    assert!(!acacia_script_cs::ffi::world_ptr::has_active_world_ptr());
}

#[test]
fn failed_exit_retries_then_allows_a_second_managed_generation() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    reset_generation_test_callbacks();
    GENERATION_EXIT_STATUS.with(|status| status.set(37));

    let mut world = acacia_ecs::World::new();
    let first_owner = start_test_generation(&mut world);
    let live_entity = world.spawn();
    let placeholder_entity = world.spawn();
    let live_type = ScriptTypeId(11);
    let placeholder_type = ScriptTypeId(12);
    register_generation_test_script(&mut world, live_type);
    let first_attachment = attach_generation_test_script(&mut world, live_entity, live_type, 101);
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            placeholder_entity,
            placeholder_type,
            ManagedScriptEntry::new(
                ScriptSlot::new(
                    GCHandle(0),
                    entity_bits(placeholder_entity),
                    CallbackMask::NONE,
                ),
                Vec::new(),
            ),
            0,
        )
        .expect("insert generation-one placeholder");
    acacia_scripting_core::managed_component::attach(
        &mut world,
        placeholder_entity,
        placeholder_type,
        true,
    );

    assert_eq!(
        teardown_managed_play(&mut world),
        Err("managed administrative play exit failed with code 37".to_string())
    );
    assert_eq!(world.resource::<ManagedPlaySessionOwner>().0, first_owner);
    assert!(world.get_resource::<ManagedWebRuntimeResource>().is_some());
    assert!(world.resource::<ManagedScriptStore>().is_empty());
    assert!(
        world
            .get_resource::<acacia_script_cs::systems::ScriptDispatchIndex>()
            .is_none()
    );

    GENERATION_EXIT_STATUS.with(|status| status.set(0));
    assert_eq!(teardown_managed_play(&mut world), Ok(0));
    let second_owner = start_test_generation(&mut world);
    assert_ne!(second_owner, first_owner);
    register_generation_test_script(&mut world, live_type);
    let second_attachment = attach_generation_test_script(&mut world, live_entity, live_type, 202);
    assert_ne!(second_attachment, first_attachment);
    assert!(
        !world
            .resource::<ManagedScriptStore>()
            .contains(placeholder_entity, placeholder_type)
    );
    assert_eq!(teardown_managed_play(&mut world), Ok(1));
    assert!(world.get_resource::<ManagedPlaySessionOwner>().is_none());
    assert!(world.get_resource::<ManagedWebRuntimeResource>().is_none());
    assert_eq!(GENERATION_BEGIN_CALLS.with(Cell::get), 2);
    assert_eq!(GENERATION_BEGIN_EXIT_CALLS.with(Cell::get), 3);
    assert_eq!(GENERATION_EXIT_CALLS.with(Cell::get), 3);
}

#[test]
fn failed_begin_exit_preserves_the_generation_for_retry() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    reset_generation_test_callbacks();

    let mut world = acacia_ecs::World::new();
    let owner = start_test_generation(&mut world);
    let entity = world.spawn();
    let script_type_id = ScriptTypeId(21);
    register_generation_test_script(&mut world, script_type_id);
    attach_generation_test_script(&mut world, entity, script_type_id, 303);
    GENERATION_BEGIN_EXIT_STATUS.with(|status| status.set(43));

    assert_eq!(
        teardown_managed_play(&mut world),
        Err("managed administrative play begin-exit failed with code 43".to_string())
    );
    assert_eq!(world.resource::<ManagedPlaySessionOwner>().0, owner);
    assert_eq!(
        world
            .resource::<ManagedScriptStore>()
            .get(entity, script_type_id)
            .expect("retained script")
            .slot()
            .gc_handle,
        303
    );
    assert_eq!(GENERATION_EXIT_CALLS.with(Cell::get), 0);

    GENERATION_BEGIN_EXIT_STATUS.with(|status| status.set(0));
    assert_eq!(teardown_managed_play(&mut world), Ok(1));
    assert!(world.get_resource::<ManagedPlaySessionOwner>().is_none());
    assert_eq!(GENERATION_EXIT_CALLS.with(Cell::get), 1);
}

#[test]
fn failed_begin_generation_uses_loader_cleanup_and_allows_retry() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    reset_generation_test_callbacks();

    let mut world = acacia_ecs::World::new();
    let retry_snapshot = ManagedScriptRetrySnapshot::capture(&world);
    let failed_owner = prepare_test_generation(&mut world);
    GENERATION_BEGIN_STATUS.with(|status| status.set(47));

    assert_eq!(
        activate_prepared_test_generation(&mut world),
        Err("managed play begin-generation failed with code 47".to_string())
    );
    assert_eq!(world.resource::<ManagedPlaySessionOwner>().0, failed_owner);
    cleanup_loaded_managed_play_setup(&mut world, &retry_snapshot)
        .expect("loader cleanup after begin-generation failure");

    GENERATION_BEGIN_STATUS.with(|status| status.set(0));
    let succeeding_owner = start_test_generation(&mut world);
    assert_ne!(succeeding_owner, failed_owner);
    assert_eq!(teardown_managed_play(&mut world), Ok(0));
    assert_eq!(GENERATION_BEGIN_CALLS.with(Cell::get), 2);
}

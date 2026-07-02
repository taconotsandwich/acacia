use std::cell::Cell;
use std::mem;

use acacia_ecs::world::World;
use acacia_physics::events::{CollisionEventKind, TriggerEventKind};
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::StatusCode;

use super::dispatch::{collision_event_kind_to_u8, trigger_event_kind_to_u8};
use super::*;

#[test]
fn ffi_contact_point_size() {
    assert_eq!(mem::size_of::<FfiContactPoint>(), 32);
    assert_eq!(mem::align_of::<FfiContactPoint>(), 4);
}

#[test]
fn collision_event_kind_encoding() {
    assert_eq!(collision_event_kind_to_u8(CollisionEventKind::Enter), 0);
    assert_eq!(collision_event_kind_to_u8(CollisionEventKind::Stay), 1);
    assert_eq!(collision_event_kind_to_u8(CollisionEventKind::Exit), 2);
}

#[test]
fn trigger_event_kind_encoding() {
    assert_eq!(trigger_event_kind_to_u8(TriggerEventKind::Enter), 0);
    assert_eq!(trigger_event_kind_to_u8(TriggerEventKind::Stay), 1);
    assert_eq!(trigger_event_kind_to_u8(TriggerEventKind::Exit), 2);
}

#[test]
fn register_collision_callback_success() {
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher::new());
    set_world_ptr(&mut world as *mut World);

    unsafe extern "C" fn dummy(
        _gc: u64,
        _e: u64,
        _o: u64,
        _k: u8,
        _c: *const u8,
        _cl: i32,
        _i: f32,
    ) {
    }

    let status = unsafe { acacia_script_register_collision_callback(Some(dummy)) };
    assert_eq!(status, StatusCode::Ok);

    let d = world.get_resource::<ScriptDispatcher>().unwrap();
    assert!(d.on_collision.is_some());

    clear_world_ptr();
}

#[test]
fn register_trigger_callback_success() {
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher::new());
    set_world_ptr(&mut world as *mut World);

    unsafe extern "C" fn dummy(_gc: u64, _e: u64, _o: u64, _k: u8) {}

    let status = unsafe { acacia_script_register_trigger_callback(Some(dummy)) };
    assert_eq!(status, StatusCode::Ok);

    let d = world.get_resource::<ScriptDispatcher>().unwrap();
    assert!(d.on_trigger.is_some());

    clear_world_ptr();
}

#[test]
fn register_collision_callback_no_world() {
    clear_world_ptr();
    let status = unsafe { acacia_script_register_collision_callback(None) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn register_trigger_callback_no_world() {
    clear_world_ptr();
    let status = unsafe { acacia_script_register_trigger_callback(None) };
    assert_eq!(status, StatusCode::InternalError);
}

thread_local! {
    static COLLISION_CALLS: Cell<u32> = const { Cell::new(0) };
    static TRIGGER_CALLS: Cell<u32> = const { Cell::new(0) };
    static LAST_COLLISION_KIND: Cell<u8> = const { Cell::new(255) };
    static LAST_TRIGGER_KIND: Cell<u8> = const { Cell::new(255) };
}

fn reset_counters() {
    COLLISION_CALLS.with(|c| c.set(0));
    TRIGGER_CALLS.with(|c| c.set(0));
    LAST_COLLISION_KIND.with(|c| c.set(255));
    LAST_TRIGGER_KIND.with(|c| c.set(255));
}

unsafe extern "C" fn mock_on_collision(
    _gc: u64,
    _e: u64,
    _o: u64,
    kind: u8,
    _c: *const u8,
    _cl: i32,
    _i: f32,
) {
    COLLISION_CALLS.with(|c| c.set(c.get() + 1));
    LAST_COLLISION_KIND.with(|c| c.set(kind));
}

unsafe extern "C" fn mock_on_trigger(_gc: u64, _e: u64, _o: u64, kind: u8) {
    TRIGGER_CALLS.with(|c| c.set(c.get() + 1));
    LAST_TRIGGER_KIND.with(|c| c.set(kind));
}

#[test]
fn dispatch_collision_events_noop_without_callback() {
    reset_counters();
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher::new());

    dispatch_collision_events(&mut world);
    assert_eq!(COLLISION_CALLS.with(|c| c.get()), 0);
}

#[test]
fn dispatch_trigger_events_noop_without_callback() {
    reset_counters();
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher::new());

    dispatch_trigger_events(&mut world);
    assert_eq!(TRIGGER_CALLS.with(|c| c.get()), 0);
}

#[test]
fn dispatch_collision_noop_without_physics_world() {
    reset_counters();
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.on_collision = Some(mock_on_collision);
    world.insert_resource(dispatcher);

    dispatch_collision_events(&mut world);
    assert_eq!(COLLISION_CALLS.with(|c| c.get()), 0);
}

#[test]
fn dispatch_trigger_noop_without_physics_world() {
    reset_counters();
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.on_trigger = Some(mock_on_trigger);
    world.insert_resource(dispatcher);

    dispatch_trigger_events(&mut world);
    assert_eq!(TRIGGER_CALLS.with(|c| c.get()), 0);
}

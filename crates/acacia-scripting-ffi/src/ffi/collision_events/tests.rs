use std::cell::Cell;
use std::mem;

use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::StatusCode;

use super::*;

#[test]
fn ffi_contact_point_3d_size() {
    assert_eq!(mem::size_of::<FfiContactPoint3D>(), 32);
    assert_eq!(mem::align_of::<FfiContactPoint3D>(), 4);
}

#[test]
fn ffi_contact_point_2d_size() {
    assert_eq!(mem::size_of::<FfiContactPoint2D>(), 24);
    assert_eq!(mem::align_of::<FfiContactPoint2D>(), 4);
}

#[test]
#[cfg(feature = "acacia-physics3d")]
fn collision_event_kind_3d_encoding() {
    use acacia_physics3d::events::CollisionEventKind3D;

    assert_eq!(
        super::dispatch::collision_event_kind_3d_to_u8(CollisionEventKind3D::Enter),
        0
    );
    assert_eq!(
        super::dispatch::collision_event_kind_3d_to_u8(CollisionEventKind3D::Stay),
        1
    );
    assert_eq!(
        super::dispatch::collision_event_kind_3d_to_u8(CollisionEventKind3D::Exit),
        2
    );
}

#[test]
#[cfg(feature = "acacia-physics2d")]
fn collision_event_kind_2d_encoding() {
    use acacia_physics2d::events::CollisionEventKind2D;

    assert_eq!(
        super::dispatch::collision_event_kind_2d_to_u8(CollisionEventKind2D::Enter),
        0
    );
    assert_eq!(
        super::dispatch::collision_event_kind_2d_to_u8(CollisionEventKind2D::Stay),
        1
    );
    assert_eq!(
        super::dispatch::collision_event_kind_2d_to_u8(CollisionEventKind2D::Exit),
        2
    );
}

#[test]
#[cfg(feature = "acacia-physics3d")]
fn trigger_event_kind_3d_encoding() {
    use acacia_physics3d::events::TriggerEventKind3D;

    assert_eq!(
        super::dispatch::trigger_event_kind_3d_to_u8(TriggerEventKind3D::Enter),
        0
    );
    assert_eq!(
        super::dispatch::trigger_event_kind_3d_to_u8(TriggerEventKind3D::Stay),
        1
    );
    assert_eq!(
        super::dispatch::trigger_event_kind_3d_to_u8(TriggerEventKind3D::Exit),
        2
    );
}

#[test]
#[cfg(feature = "acacia-physics2d")]
fn trigger_event_kind_2d_encoding() {
    use acacia_physics2d::events::TriggerEventKind2D;

    assert_eq!(
        super::dispatch::trigger_event_kind_2d_to_u8(TriggerEventKind2D::Enter),
        0
    );
    assert_eq!(
        super::dispatch::trigger_event_kind_2d_to_u8(TriggerEventKind2D::Stay),
        1
    );
    assert_eq!(
        super::dispatch::trigger_event_kind_2d_to_u8(TriggerEventKind2D::Exit),
        2
    );
}

unsafe extern "C" fn dummy_collision_3d(
    _gc: u64,
    _e: u64,
    _o: u64,
    _k: u8,
    _c: *const u8,
    _cl: i32,
    _i: f32,
) {
}

unsafe extern "C" fn dummy_collision_2d(
    _gc: u64,
    _e: u64,
    _o: u64,
    _k: u8,
    _c: *const u8,
    _cl: i32,
    _normal: f32,
    _tangent: f32,
) {
}

unsafe extern "C" fn dummy_trigger(_gc: u64, _e: u64, _o: u64, _k: u8) {}

#[test]
fn register_collision_callback_3d_success() {
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher::new());
    set_world_ptr(&mut world as *mut World);

    let status = unsafe { acacia_script_register_collision_callback_3d(Some(dummy_collision_3d)) };
    assert_eq!(status, StatusCode::Ok);

    let d = world.get_resource::<ScriptDispatcher>().unwrap();
    assert!(d.on_collision_3d.is_some());

    clear_world_ptr();
}

#[test]
fn register_trigger_callback_3d_success() {
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher::new());
    set_world_ptr(&mut world as *mut World);

    let status = unsafe { acacia_script_register_trigger_callback_3d(Some(dummy_trigger)) };
    assert_eq!(status, StatusCode::Ok);

    let d = world.get_resource::<ScriptDispatcher>().unwrap();
    assert!(d.on_trigger_3d.is_some());

    clear_world_ptr();
}

#[test]
fn register_collision_callback_2d_success() {
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher::new());
    set_world_ptr(&mut world as *mut World);

    let status = unsafe { acacia_script_register_collision_callback_2d(Some(dummy_collision_2d)) };
    assert_eq!(status, StatusCode::Ok);

    let d = world.get_resource::<ScriptDispatcher>().unwrap();
    assert!(d.on_collision_2d.is_some());

    clear_world_ptr();
}

#[test]
fn register_trigger_callback_2d_success() {
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher::new());
    set_world_ptr(&mut world as *mut World);

    let status = unsafe { acacia_script_register_trigger_callback_2d(Some(dummy_trigger)) };
    assert_eq!(status, StatusCode::Ok);

    let d = world.get_resource::<ScriptDispatcher>().unwrap();
    assert!(d.on_trigger_2d.is_some());

    clear_world_ptr();
}

#[test]
fn register_collision_callback_3d_no_world() {
    clear_world_ptr();
    let status = unsafe { acacia_script_register_collision_callback_3d(None) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn register_trigger_callback_3d_no_world() {
    clear_world_ptr();
    let status = unsafe { acacia_script_register_trigger_callback_3d(None) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn register_collision_callback_2d_no_world() {
    clear_world_ptr();
    let status = unsafe { acacia_script_register_collision_callback_2d(None) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn register_trigger_callback_2d_no_world() {
    clear_world_ptr();
    let status = unsafe { acacia_script_register_trigger_callback_2d(None) };
    assert_eq!(status, StatusCode::InternalError);
}

thread_local! {
    static COLLISION_CALLS: Cell<u32> = const { Cell::new(0) };
    static TRIGGER_CALLS: Cell<u32> = const { Cell::new(0) };
}

fn reset_counters() {
    COLLISION_CALLS.with(|c| c.set(0));
    TRIGGER_CALLS.with(|c| c.set(0));
}

unsafe extern "C" fn mock_on_collision_3d(
    _gc: u64,
    _e: u64,
    _o: u64,
    _kind: u8,
    _c: *const u8,
    _cl: i32,
    _i: f32,
) {
    COLLISION_CALLS.with(|c| c.set(c.get() + 1));
}

unsafe extern "C" fn mock_on_collision_2d(
    _gc: u64,
    _e: u64,
    _o: u64,
    _kind: u8,
    _c: *const u8,
    _cl: i32,
    _normal: f32,
    _tangent: f32,
) {
    COLLISION_CALLS.with(|c| c.set(c.get() + 1));
}

unsafe extern "C" fn mock_on_trigger(_gc: u64, _e: u64, _o: u64, _kind: u8) {
    TRIGGER_CALLS.with(|c| c.set(c.get() + 1));
}

#[test]
fn dispatch_collision_events_3d_noop_without_physics_world() {
    reset_counters();
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.on_collision_3d = Some(mock_on_collision_3d);
    world.insert_resource(dispatcher);

    dispatch_collision_events_3d(&mut world);
    assert_eq!(COLLISION_CALLS.with(|c| c.get()), 0);
}

#[test]
fn dispatch_trigger_events_3d_noop_without_physics_world() {
    reset_counters();
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.on_trigger_3d = Some(mock_on_trigger);
    world.insert_resource(dispatcher);

    dispatch_trigger_events_3d(&mut world);
    assert_eq!(TRIGGER_CALLS.with(|c| c.get()), 0);
}

#[test]
fn dispatch_collision_events_2d_noop_without_physics_world() {
    reset_counters();
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.on_collision_2d = Some(mock_on_collision_2d);
    world.insert_resource(dispatcher);

    dispatch_collision_events_2d(&mut world);
    assert_eq!(COLLISION_CALLS.with(|c| c.get()), 0);
}

#[test]
fn dispatch_trigger_events_2d_noop_without_physics_world() {
    reset_counters();
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.on_trigger_2d = Some(mock_on_trigger);
    world.insert_resource(dispatcher);

    dispatch_trigger_events_2d(&mut world);
    assert_eq!(TRIGGER_CALLS.with(|c| c.get()), 0);
}

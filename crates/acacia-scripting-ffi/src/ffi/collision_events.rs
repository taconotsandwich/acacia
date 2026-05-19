use acacia_core::Entity;
use acacia_ecs::script_slot::ScriptSlot;
use acacia_ecs::script_type_map::ScriptTypeMap;
use acacia_ecs::world::World;
use acacia_physics::events::{CollisionEvent, CollisionEventKind, TriggerEvent, TriggerEventKind};
use acacia_physics::PhysicsWorld;

use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_resource_optional;
use acacia_scripting_core::StatusCode;

/// FFI-safe contact point matching the layout expected by the managed runtime.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiContactPoint {
    pub position_x: f32,
    pub position_y: f32,
    pub position_z: f32,
    pub normal_x: f32,
    pub normal_y: f32,
    pub normal_z: f32,
    pub penetration: f32,
    pub impulse: f32,
}

fn collision_event_kind_to_u8(kind: CollisionEventKind) -> u8 {
    match kind {
        CollisionEventKind::Enter => 0,
        CollisionEventKind::Stay => 1,
        CollisionEventKind::Exit => 2,
    }
}

fn trigger_event_kind_to_u8(kind: TriggerEventKind) -> u8 {
    match kind {
        TriggerEventKind::Enter => 0,
        TriggerEventKind::Stay => 1,
        TriggerEventKind::Exit => 2,
    }
}

fn entity_bits(e: Entity) -> u64 {
    (e.generation() as u64) << 32 | e.index() as u64
}

/// Register the collision event callback.
///
/// # Safety
///
/// `callback` must be a valid function pointer with the `OnCollisionFn`
/// signature, or `None`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_register_collision_callback(
    callback: Option<acacia_scripting_core::dispatch::OnCollisionFn>,
) -> StatusCode {
    match write_resource_optional::<ScriptDispatcher, _>(|dispatcher| {
        dispatcher.on_collision = callback;
        StatusCode::Ok
    }) {
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("ScriptDispatcher resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Register the trigger event callback.
///
/// # Safety
///
/// `callback` must be a valid function pointer with the `OnTriggerFn`
/// signature, or `None`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_register_trigger_callback(
    callback: Option<acacia_scripting_core::dispatch::OnTriggerFn>,
) -> StatusCode {
    match write_resource_optional::<ScriptDispatcher, _>(|dispatcher| {
        dispatcher.on_trigger = callback;
        StatusCode::Ok
    }) {
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("ScriptDispatcher resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Shared collision dispatch context to avoid passing too many arguments.
struct CollisionDispatchCtx {
    on_collision: acacia_scripting_core::dispatch::OnCollisionFn,
    kind: u8,
    contacts_ptr: *const u8,
    contacts_len: i32,
    total_impulse: f32,
}

/// Drain collision events from the physics world and dispatch them to scripts.
///
/// For each collision event, both `entity_a` and `entity_b` are checked for
/// scripts. Each script on the involved entities receives the callback with
/// the "other" entity.
///
/// The World pointer must be set before calling this function.
pub fn dispatch_collision_events(world: &mut World) {
    let on_collision = match world.get_resource::<ScriptDispatcher>() {
        Some(d) => d.on_collision,
        None => return,
    };
    let on_collision = match on_collision {
        Some(f) => f,
        None => return,
    };

    let events: Vec<CollisionEvent> = match world.get_resource_mut::<PhysicsWorld>() {
        Some(pw) => pw.drain_collision_events(),
        None => return,
    };

    for event in &events {
        let contacts: Vec<FfiContactPoint> = event
            .contact_points
            .iter()
            .map(|c| FfiContactPoint {
                position_x: c.position.x,
                position_y: c.position.y,
                position_z: c.position.z,
                normal_x: c.normal.x,
                normal_y: c.normal.y,
                normal_z: c.normal.z,
                penetration: c.penetration,
                impulse: c.impulse,
            })
            .collect();

        let ctx = CollisionDispatchCtx {
            on_collision,
            kind: collision_event_kind_to_u8(event.kind),
            contacts_ptr: contacts.as_ptr() as *const u8,
            contacts_len: contacts.len() as i32,
            total_impulse: event.total_normal_impulse,
        };

        let a_bits = entity_bits(event.entity_a);
        let b_bits = entity_bits(event.entity_b);

        dispatch_collision_to_scripts(world, &ctx, event.entity_a, a_bits, b_bits);
        dispatch_collision_to_scripts(world, &ctx, event.entity_b, b_bits, a_bits);
    }
}

fn dispatch_collision_to_scripts(
    world: &mut World,
    ctx: &CollisionDispatchCtx,
    entity: Entity,
    self_bits: u64,
    other_bits: u64,
) {
    if !world.is_alive(entity) {
        return;
    }

    let script_comps: Vec<_> = match world.get_resource::<ScriptTypeMap>() {
        Some(stm) => stm.iter_script_components().map(|&(c, _)| c).collect(),
        None => return,
    };

    for comp_id in &script_comps {
        let slot = unsafe {
            match world.get_component_ptr_mut_by_id(entity, *comp_id) {
                Some(ptr) => &*(ptr as *const ScriptSlot),
                None => continue,
            }
        };
        if slot.enabled != 0 {
            unsafe {
                (ctx.on_collision)(
                    slot.gc_handle,
                    self_bits,
                    other_bits,
                    ctx.kind,
                    ctx.contacts_ptr,
                    ctx.contacts_len,
                    ctx.total_impulse,
                );
            }
        }
    }
}

/// Drain trigger events from the physics world and dispatch them to scripts.
///
/// For each trigger event, both `entity_a` and `entity_b` are checked for
/// scripts. Each script on the involved entities receives the callback with
/// the "other" entity.
///
/// The World pointer must be set before calling this function.
pub fn dispatch_trigger_events(world: &mut World) {
    let on_trigger = match world.get_resource::<ScriptDispatcher>() {
        Some(d) => d.on_trigger,
        None => return,
    };
    let on_trigger = match on_trigger {
        Some(f) => f,
        None => return,
    };

    let events: Vec<TriggerEvent> = match world.get_resource_mut::<PhysicsWorld>() {
        Some(pw) => pw.drain_trigger_events(),
        None => return,
    };

    for event in &events {
        let kind = trigger_event_kind_to_u8(event.kind);

        let a_bits = entity_bits(event.entity_a);
        let b_bits = entity_bits(event.entity_b);

        dispatch_trigger_to_scripts(world, on_trigger, event.entity_a, a_bits, b_bits, kind);
        dispatch_trigger_to_scripts(world, on_trigger, event.entity_b, b_bits, a_bits, kind);
    }
}

fn dispatch_trigger_to_scripts(
    world: &mut World,
    on_trigger: acacia_scripting_core::dispatch::OnTriggerFn,
    entity: Entity,
    entity_bits: u64,
    other_bits: u64,
    kind: u8,
) {
    if !world.is_alive(entity) {
        return;
    }

    let script_comps: Vec<_> = match world.get_resource::<ScriptTypeMap>() {
        Some(stm) => stm.iter_script_components().map(|&(c, _)| c).collect(),
        None => return,
    };

    for comp_id in &script_comps {
        let slot = unsafe {
            match world.get_component_ptr_mut_by_id(entity, *comp_id) {
                Some(ptr) => &*(ptr as *const ScriptSlot),
                None => continue,
            }
        };
        if slot.enabled != 0 {
            unsafe {
                on_trigger(slot.gc_handle, entity_bits, other_bits, kind);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::mem;

    use acacia_ecs::world::World;

    use super::*;
    use acacia_scripting_core::dispatch::ScriptDispatcher;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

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
}

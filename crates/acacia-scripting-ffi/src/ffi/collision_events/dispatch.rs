use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_physics::events::{CollisionEvent, CollisionEventKind, TriggerEvent, TriggerEventKind};
use acacia_physics::PhysicsWorld;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;

use super::FfiContactPoint;

pub(super) fn collision_event_kind_to_u8(kind: CollisionEventKind) -> u8 {
    match kind {
        CollisionEventKind::Enter => 0,
        CollisionEventKind::Stay => 1,
        CollisionEventKind::Exit => 2,
    }
}

pub(super) fn trigger_event_kind_to_u8(kind: TriggerEventKind) -> u8 {
    match kind {
        TriggerEventKind::Enter => 0,
        TriggerEventKind::Stay => 1,
        TriggerEventKind::Exit => 2,
    }
}

fn entity_bits(e: Entity) -> u64 {
    (e.generation() as u64) << 32 | e.index() as u64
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

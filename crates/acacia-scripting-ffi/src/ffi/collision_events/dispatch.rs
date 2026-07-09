use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;

#[cfg(feature = "acacia-physics2d")]
use acacia_physics2d::{
    CollisionEvent2D, CollisionEventKind2D, PhysicsWorlds2D, TriggerEvent2D, TriggerEventKind2D,
};
#[cfg(feature = "acacia-physics3d")]
use acacia_physics3d::events::{
    CollisionEvent3D, CollisionEventKind3D, TriggerEvent3D, TriggerEventKind3D,
};
#[cfg(feature = "acacia-physics3d")]
use acacia_physics3d::PhysicsWorld3D;

#[cfg(feature = "acacia-physics2d")]
use super::FfiContactPoint2D;
#[cfg(feature = "acacia-physics3d")]
use super::FfiContactPoint3D;

#[cfg(feature = "acacia-physics3d")]
pub(super) fn collision_event_kind_3d_to_u8(kind: CollisionEventKind3D) -> u8 {
    match kind {
        CollisionEventKind3D::Enter => 0,
        CollisionEventKind3D::Stay => 1,
        CollisionEventKind3D::Exit => 2,
    }
}

#[cfg(feature = "acacia-physics2d")]
pub(super) fn collision_event_kind_2d_to_u8(kind: CollisionEventKind2D) -> u8 {
    match kind {
        CollisionEventKind2D::Enter => 0,
        CollisionEventKind2D::Stay => 1,
        CollisionEventKind2D::Exit => 2,
    }
}

#[cfg(feature = "acacia-physics3d")]
pub(super) fn trigger_event_kind_3d_to_u8(kind: TriggerEventKind3D) -> u8 {
    match kind {
        TriggerEventKind3D::Enter => 0,
        TriggerEventKind3D::Stay => 1,
        TriggerEventKind3D::Exit => 2,
    }
}

#[cfg(feature = "acacia-physics2d")]
pub(super) fn trigger_event_kind_2d_to_u8(kind: TriggerEventKind2D) -> u8 {
    match kind {
        TriggerEventKind2D::Enter => 0,
        TriggerEventKind2D::Stay => 1,
        TriggerEventKind2D::Exit => 2,
    }
}

fn entity_bits(e: Entity) -> u64 {
    (e.generation() as u64) << 32 | e.index() as u64
}

fn script_components(world: &World) -> Option<Vec<ComponentTypeId>> {
    world
        .get_resource::<ScriptTypeMap>()
        .map(|stm| stm.iter_script_components().map(|&(c, _)| c).collect())
}

#[cfg(feature = "acacia-physics3d")]
struct CollisionDispatch3DCtx {
    on_collision: acacia_scripting_core::dispatch::OnCollision3DFn,
    kind: u8,
    contacts_ptr: *const u8,
    contacts_len: i32,
    total_impulse: f32,
}

#[cfg(feature = "acacia-physics2d")]
struct CollisionDispatch2DCtx {
    on_collision: acacia_scripting_core::dispatch::OnCollision2DFn,
    kind: u8,
    contacts_ptr: *const u8,
    contacts_len: i32,
    total_normal_impulse: f32,
    total_tangent_impulse: f32,
}

#[cfg(feature = "acacia-physics3d")]
pub fn dispatch_collision_events_3d(world: &mut World) {
    let Some(on_collision) = world
        .get_resource::<ScriptDispatcher>()
        .and_then(|d| d.on_collision_3d)
    else {
        return;
    };

    let events: Vec<CollisionEvent3D> = match world.get_resource_mut::<PhysicsWorld3D>() {
        Some(pw) => pw.drain_collision_events(),
        None => return,
    };

    for event in &events {
        let contacts: Vec<FfiContactPoint3D> = event
            .contact_points
            .iter()
            .map(|c| FfiContactPoint3D {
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

        let ctx = CollisionDispatch3DCtx {
            on_collision,
            kind: collision_event_kind_3d_to_u8(event.kind),
            contacts_ptr: contacts.as_ptr() as *const u8,
            contacts_len: contacts.len() as i32,
            total_impulse: event.total_normal_impulse,
        };

        let a_bits = entity_bits(event.entity_a);
        let b_bits = entity_bits(event.entity_b);

        dispatch_collision_3d_to_scripts(world, &ctx, event.entity_a, a_bits, b_bits);
        dispatch_collision_3d_to_scripts(world, &ctx, event.entity_b, b_bits, a_bits);
    }
}

#[cfg(not(feature = "acacia-physics3d"))]
pub fn dispatch_collision_events_3d(_world: &mut World) {}

#[cfg(feature = "acacia-physics2d")]
pub fn dispatch_collision_events_2d(world: &mut World) {
    let Some(on_collision) = world
        .get_resource::<ScriptDispatcher>()
        .and_then(|d| d.on_collision_2d)
    else {
        return;
    };

    let events: Vec<CollisionEvent2D> = match world.get_resource::<PhysicsWorlds2D>() {
        Some(worlds) => worlds
            .iter()
            .flat_map(|(_, physics_world)| physics_world.collision_events().iter().cloned())
            .collect(),
        None => return,
    };

    for event in &events {
        let contacts: Vec<FfiContactPoint2D> = event
            .contact_points
            .iter()
            .map(|c| FfiContactPoint2D {
                position_x: c.position.x,
                position_y: c.position.y,
                normal_x: c.normal.x,
                normal_y: c.normal.y,
                penetration: c.penetration,
                impulse: c.impulse,
            })
            .collect();

        let ctx = CollisionDispatch2DCtx {
            on_collision,
            kind: collision_event_kind_2d_to_u8(event.kind),
            contacts_ptr: contacts.as_ptr() as *const u8,
            contacts_len: contacts.len() as i32,
            total_normal_impulse: event.total_normal_impulse,
            total_tangent_impulse: event.total_tangent_impulse,
        };

        let a_bits = entity_bits(event.entity_a);
        let b_bits = entity_bits(event.entity_b);

        dispatch_collision_2d_to_scripts(world, &ctx, event.entity_a, a_bits, b_bits);
        dispatch_collision_2d_to_scripts(world, &ctx, event.entity_b, b_bits, a_bits);
    }
}

#[cfg(not(feature = "acacia-physics2d"))]
pub fn dispatch_collision_events_2d(_world: &mut World) {}

#[cfg(feature = "acacia-physics3d")]
fn dispatch_collision_3d_to_scripts(
    world: &mut World,
    ctx: &CollisionDispatch3DCtx,
    entity: Entity,
    self_bits: u64,
    other_bits: u64,
) {
    let Some(script_comps) = script_components(world) else {
        return;
    };

    for comp_id in &script_comps {
        dispatch_collision_3d_to_script(world, ctx, entity, self_bits, other_bits, *comp_id);
    }
}

#[cfg(feature = "acacia-physics3d")]
fn dispatch_collision_3d_to_script(
    world: &mut World,
    ctx: &CollisionDispatch3DCtx,
    entity: Entity,
    self_bits: u64,
    other_bits: u64,
    comp_id: ComponentTypeId,
) {
    if !world.is_alive(entity) {
        return;
    }

    let slot = unsafe {
        match world.get_component_ptr_mut_by_id(entity, comp_id) {
            Some(ptr) => &*(ptr as *const ScriptSlot),
            None => return,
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

#[cfg(feature = "acacia-physics2d")]
fn dispatch_collision_2d_to_scripts(
    world: &mut World,
    ctx: &CollisionDispatch2DCtx,
    entity: Entity,
    self_bits: u64,
    other_bits: u64,
) {
    let Some(script_comps) = script_components(world) else {
        return;
    };

    for comp_id in &script_comps {
        dispatch_collision_2d_to_script(world, ctx, entity, self_bits, other_bits, *comp_id);
    }
}

#[cfg(feature = "acacia-physics2d")]
fn dispatch_collision_2d_to_script(
    world: &mut World,
    ctx: &CollisionDispatch2DCtx,
    entity: Entity,
    self_bits: u64,
    other_bits: u64,
    comp_id: ComponentTypeId,
) {
    if !world.is_alive(entity) {
        return;
    }

    let slot = unsafe {
        match world.get_component_ptr_mut_by_id(entity, comp_id) {
            Some(ptr) => &*(ptr as *const ScriptSlot),
            None => return,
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
                ctx.total_normal_impulse,
                ctx.total_tangent_impulse,
            );
        }
    }
}

#[cfg(feature = "acacia-physics3d")]
pub fn dispatch_trigger_events_3d(world: &mut World) {
    let Some(on_trigger) = world
        .get_resource::<ScriptDispatcher>()
        .and_then(|d| d.on_trigger_3d)
    else {
        return;
    };

    let events: Vec<TriggerEvent3D> = match world.get_resource_mut::<PhysicsWorld3D>() {
        Some(pw) => pw.drain_trigger_events(),
        None => return,
    };

    for event in &events {
        let kind = trigger_event_kind_3d_to_u8(event.kind);
        let a_bits = entity_bits(event.entity_a);
        let b_bits = entity_bits(event.entity_b);

        dispatch_trigger_3d_to_scripts(world, on_trigger, event.entity_a, a_bits, b_bits, kind);
        dispatch_trigger_3d_to_scripts(world, on_trigger, event.entity_b, b_bits, a_bits, kind);
    }
}

#[cfg(not(feature = "acacia-physics3d"))]
pub fn dispatch_trigger_events_3d(_world: &mut World) {}

#[cfg(feature = "acacia-physics2d")]
pub fn dispatch_trigger_events_2d(world: &mut World) {
    let Some(on_trigger) = world
        .get_resource::<ScriptDispatcher>()
        .and_then(|d| d.on_trigger_2d)
    else {
        return;
    };

    let events: Vec<TriggerEvent2D> = match world.get_resource::<PhysicsWorlds2D>() {
        Some(worlds) => worlds
            .iter()
            .flat_map(|(_, physics_world)| physics_world.trigger_events().iter().cloned())
            .collect(),
        None => return,
    };

    for event in &events {
        let kind = trigger_event_kind_2d_to_u8(event.kind);
        let a_bits = entity_bits(event.entity_a);
        let b_bits = entity_bits(event.entity_b);

        dispatch_trigger_2d_to_scripts(world, on_trigger, event.entity_a, a_bits, b_bits, kind);
        dispatch_trigger_2d_to_scripts(world, on_trigger, event.entity_b, b_bits, a_bits, kind);
    }
}

#[cfg(not(feature = "acacia-physics2d"))]
pub fn dispatch_trigger_events_2d(_world: &mut World) {}

#[cfg(feature = "acacia-physics3d")]
fn dispatch_trigger_3d_to_scripts(
    world: &mut World,
    on_trigger: acacia_scripting_core::dispatch::OnTrigger3DFn,
    entity: Entity,
    entity_bits: u64,
    other_bits: u64,
    kind: u8,
) {
    let Some(script_comps) = script_components(world) else {
        return;
    };

    for comp_id in &script_comps {
        dispatch_trigger_3d_to_script(
            world,
            on_trigger,
            entity,
            entity_bits,
            other_bits,
            kind,
            *comp_id,
        );
    }
}

#[cfg(feature = "acacia-physics3d")]
fn dispatch_trigger_3d_to_script(
    world: &mut World,
    on_trigger: acacia_scripting_core::dispatch::OnTrigger3DFn,
    entity: Entity,
    entity_bits: u64,
    other_bits: u64,
    kind: u8,
    comp_id: ComponentTypeId,
) {
    if !world.is_alive(entity) {
        return;
    }

    let slot = unsafe {
        match world.get_component_ptr_mut_by_id(entity, comp_id) {
            Some(ptr) => &*(ptr as *const ScriptSlot),
            None => return,
        }
    };
    if slot.enabled != 0 {
        unsafe {
            on_trigger(slot.gc_handle, entity_bits, other_bits, kind);
        }
    }
}

#[cfg(feature = "acacia-physics2d")]
fn dispatch_trigger_2d_to_scripts(
    world: &mut World,
    on_trigger: acacia_scripting_core::dispatch::OnTrigger2DFn,
    entity: Entity,
    entity_bits: u64,
    other_bits: u64,
    kind: u8,
) {
    let Some(script_comps) = script_components(world) else {
        return;
    };

    for comp_id in &script_comps {
        dispatch_trigger_2d_to_script(
            world,
            on_trigger,
            entity,
            entity_bits,
            other_bits,
            kind,
            *comp_id,
        );
    }
}

#[cfg(feature = "acacia-physics2d")]
fn dispatch_trigger_2d_to_script(
    world: &mut World,
    on_trigger: acacia_scripting_core::dispatch::OnTrigger2DFn,
    entity: Entity,
    entity_bits: u64,
    other_bits: u64,
    kind: u8,
    comp_id: ComponentTypeId,
) {
    if !world.is_alive(entity) {
        return;
    }

    let slot = unsafe {
        match world.get_component_ptr_mut_by_id(entity, comp_id) {
            Some(ptr) => &*(ptr as *const ScriptSlot),
            None => return,
        }
    };
    if slot.enabled != 0 {
        unsafe {
            on_trigger(slot.gc_handle, entity_bits, other_bits, kind);
        }
    }
}

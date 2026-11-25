use acacia_ecs::world::World;
use acacia_physics2d::{
    CollisionEvent2D, CollisionEventKind2D, PhysicsWorlds2D, TriggerEvent2D, TriggerEventKind2D,
};
use acacia_scripting_core::managed_dispatch::{
    DispatchCollisionBatchEntry, DispatchControlBatch, dispatch_controls,
};
use acacia_scripting_core::script_packet::{DispatchContactPoint2D, DispatchTriggerEntry};
use acacia_scripting_ffi::ffi::collision_events::dispatch::{
    enabled_script_handles, entity_bits, has_managed_dispatch,
};

fn collision_event_kind_2d_to_u8(kind: CollisionEventKind2D) -> u8 {
    match kind {
        CollisionEventKind2D::Enter => 0,
        CollisionEventKind2D::Stay => 1,
        CollisionEventKind2D::Exit => 2,
    }
}

fn trigger_event_kind_2d_to_u8(kind: TriggerEventKind2D) -> u8 {
    match kind {
        TriggerEventKind2D::Enter => 0,
        TriggerEventKind2D::Stay => 1,
        TriggerEventKind2D::Exit => 2,
    }
}

pub(crate) fn dispatch_collision_events_2d(world: &mut World) {
    if !has_managed_dispatch(world) {
        return;
    }
    let events: Vec<CollisionEvent2D> = match world.get_resource::<PhysicsWorlds2D>() {
        Some(worlds) => worlds
            .iter()
            .flat_map(|(_, physics_world)| physics_world.collision_events().iter().cloned())
            .collect(),
        None => return,
    };
    let mut entries = Vec::new();
    let mut contacts = Vec::new();
    for event in &events {
        let event_contacts = event
            .contact_points
            .iter()
            .map(|contact| DispatchContactPoint2D {
                position_x: contact.position.x,
                position_y: contact.position.y,
                normal_x: contact.normal.x,
                normal_y: contact.normal.y,
                penetration: contact.penetration,
                impulse: contact.impulse,
            })
            .collect::<Vec<_>>();
        let contacts_count =
            u32::try_from(event_contacts.len()).expect("2D contact count exceeds u32");
        let kind = collision_event_kind_2d_to_u8(event.kind);
        let entity_a_bits = entity_bits(event.entity_a);
        let entity_b_bits = entity_bits(event.entity_b);
        for (entity, self_bits, other_bits) in [
            (event.entity_a, entity_a_bits, entity_b_bits),
            (event.entity_b, entity_b_bits, entity_a_bits),
        ] {
            for gc_handle in enabled_script_handles(world, entity) {
                entries.push(DispatchCollisionBatchEntry {
                    gc_handle,
                    entity_bits: self_bits,
                    other_entity_bits: other_bits,
                    contacts_count,
                    impulse0: event.total_normal_impulse,
                    impulse1: event.total_tangent_impulse,
                    kind,
                });
                contacts.extend_from_slice(&event_contacts);
            }
        }
    }
    if entries.is_empty() {
        return;
    }
    dispatch_controls(
        world,
        &[DispatchControlBatch::Collision2D { entries, contacts }],
    );
}

pub(crate) fn dispatch_trigger_events_2d(world: &mut World) {
    if !has_managed_dispatch(world) {
        return;
    }
    let events: Vec<TriggerEvent2D> = match world.get_resource::<PhysicsWorlds2D>() {
        Some(worlds) => worlds
            .iter()
            .flat_map(|(_, physics_world)| physics_world.trigger_events().iter().cloned())
            .collect(),
        None => return,
    };
    let mut entries = Vec::new();
    for event in &events {
        let kind = trigger_event_kind_2d_to_u8(event.kind);
        let entity_a_bits = entity_bits(event.entity_a);
        let entity_b_bits = entity_bits(event.entity_b);
        for (entity, self_bits, other_bits) in [
            (event.entity_a, entity_a_bits, entity_b_bits),
            (event.entity_b, entity_b_bits, entity_a_bits),
        ] {
            entries.extend(
                enabled_script_handles(world, entity)
                    .into_iter()
                    .map(|gc_handle| DispatchTriggerEntry {
                        gc_handle,
                        entity_bits: self_bits,
                        other_entity_bits: other_bits,
                        kind,
                    }),
            );
        }
    }
    if entries.is_empty() {
        return;
    }
    dispatch_controls(world, &[DispatchControlBatch::Trigger2D { entries }]);
}

#[cfg(test)]
#[path = "tests/dispatch.rs"]
mod tests;

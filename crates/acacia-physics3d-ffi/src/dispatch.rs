use acacia_ecs::world::World;
use acacia_physics3d::PhysicsWorld3D;
use acacia_physics3d::events::{
    CollisionEvent3D, CollisionEventKind3D, TriggerEvent3D, TriggerEventKind3D,
};
use acacia_scripting_core::managed_dispatch::{
    DispatchCollisionBatchEntry, DispatchControlBatch, dispatch_controls,
};
use acacia_scripting_core::script_packet::{DispatchContactPoint3D, DispatchTriggerEntry};
use acacia_scripting_ffi::ffi::collision_events::dispatch::{
    enabled_script_handles, entity_bits, has_managed_dispatch,
};

fn collision_event_kind_3d_to_u8(kind: CollisionEventKind3D) -> u8 {
    match kind {
        CollisionEventKind3D::Enter => 0,
        CollisionEventKind3D::Stay => 1,
        CollisionEventKind3D::Exit => 2,
    }
}

fn trigger_event_kind_3d_to_u8(kind: TriggerEventKind3D) -> u8 {
    match kind {
        TriggerEventKind3D::Enter => 0,
        TriggerEventKind3D::Stay => 1,
        TriggerEventKind3D::Exit => 2,
    }
}

pub(crate) fn dispatch_collision_events_3d(world: &mut World) {
    if !has_managed_dispatch(world) {
        return;
    }
    // Non-draining: `physics_publish_events_3d` owns the drain and runs after
    // this set, so the ECS event streams and the managed callbacks both see
    // every event exactly once.
    let events: Vec<CollisionEvent3D> = match world.get_resource::<PhysicsWorld3D>() {
        Some(physics_world) => physics_world.collision_events().to_vec(),
        None => return,
    };
    let mut entries = Vec::new();
    let mut contacts = Vec::new();
    for event in &events {
        let event_contacts = event
            .contact_points
            .iter()
            .map(|contact| DispatchContactPoint3D {
                position_x: contact.position.x,
                position_y: contact.position.y,
                position_z: contact.position.z,
                normal_x: contact.normal.x,
                normal_y: contact.normal.y,
                normal_z: contact.normal.z,
                penetration: contact.penetration,
                impulse: contact.impulse,
            })
            .collect::<Vec<_>>();
        let contacts_count =
            u32::try_from(event_contacts.len()).expect("3D contact count exceeds u32");
        let kind = collision_event_kind_3d_to_u8(event.kind);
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
                    impulse1: 0.0,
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
        &[DispatchControlBatch::Collision3D { entries, contacts }],
    );
}

pub(crate) fn dispatch_trigger_events_3d(world: &mut World) {
    if !has_managed_dispatch(world) {
        return;
    }
    // Non-draining: see `dispatch_collision_events_3d`.
    let events: Vec<TriggerEvent3D> = match world.get_resource::<PhysicsWorld3D>() {
        Some(physics_world) => physics_world.trigger_events().to_vec(),
        None => return,
    };
    let mut entries = Vec::new();
    for event in &events {
        let kind = trigger_event_kind_3d_to_u8(event.kind);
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
    dispatch_controls(world, &[DispatchControlBatch::Trigger3D { entries }]);
}

#[cfg(test)]
#[path = "tests/dispatch.rs"]
mod tests;

use acacia_ecs::world::World;
use acacia_physics3d::PhysicsWorld3D;
use acacia_physics3d::events::TriggerEvent3D;
use acacia_scripting_core::managed_dispatch::DispatchControlBatch;
use acacia_scripting_core::script_packet::DispatchContactPoint3D;
use acacia_scripting_ffi::ffi::collision_events::dispatch::{dispatch_collision_batch, dispatch_trigger_batch};

pub(crate) fn dispatch_collision_events_3d(world: &mut World) {
    // Non-draining: `physics_publish_events_3d` owns the drain and runs after
    // this set, so the ECS event streams and the managed callbacks both see
    // every event exactly once.
    dispatch_collision_batch(
        world,
        |w| {
            w.get_resource::<PhysicsWorld3D>()
                .map(|pw| pw.collision_events().to_vec())
        },
        |event| {
            event
                .contact_points
                .iter()
                .map(|c| DispatchContactPoint3D {
                    position_x: c.position.x,
                    position_y: c.position.y,
                    position_z: c.position.z,
                    normal_x: c.normal.x,
                    normal_y: c.normal.y,
                    normal_z: c.normal.z,
                    penetration: c.penetration,
                    impulse: c.impulse,
                })
                .collect()
        },
        |event| {
            (
                event.entity_a,
                event.entity_b,
                event.kind as u8,
                event.total_normal_impulse,
                0.0,
            )
        },
        |entries, contacts| DispatchControlBatch::Collision3D { entries, contacts },
    );
}

pub(crate) fn dispatch_trigger_events_3d(world: &mut World) {
    // Non-draining: see `dispatch_collision_events_3d`.
    dispatch_trigger_batch(
        world,
        |w| {
            w.get_resource::<PhysicsWorld3D>()
                .map(|pw| pw.trigger_events().to_vec())
        },
        |event: &TriggerEvent3D| (event.entity_a, event.entity_b, event.kind as u8),
        |entries| DispatchControlBatch::Trigger3D { entries },
    );
}

#[cfg(test)]
#[path = "tests/dispatch.rs"]
mod tests;

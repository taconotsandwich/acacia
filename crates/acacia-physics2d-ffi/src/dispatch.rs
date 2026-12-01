use acacia_ecs::world::World;
use acacia_physics2d::{CollisionEvent2D, PhysicsWorlds2D, TriggerEvent2D};
use acacia_scripting_core::managed_dispatch::DispatchControlBatch;
use acacia_scripting_core::script_packet::DispatchContactPoint2D;
use acacia_scripting_ffi::ffi::collision_events::dispatch::{dispatch_collision_batch, dispatch_trigger_batch};

pub(crate) fn dispatch_collision_events_2d(world: &mut World) {
    dispatch_collision_batch(
        world,
        |w| {
            w.get_resource::<PhysicsWorlds2D>().map(|worlds| {
                worlds
                    .iter()
                    .flat_map(|(_, physics_world)| physics_world.collision_events().iter().cloned())
                    .collect::<Vec<CollisionEvent2D>>()
            })
        },
        |event| {
            event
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
                .collect()
        },
        |event| {
            (
                event.entity_a,
                event.entity_b,
                event.kind as u8,
                event.total_normal_impulse,
                event.total_tangent_impulse,
            )
        },
        |entries, contacts| DispatchControlBatch::Collision2D { entries, contacts },
    );
}

pub(crate) fn dispatch_trigger_events_2d(world: &mut World) {
    dispatch_trigger_batch(
        world,
        |w| {
            w.get_resource::<PhysicsWorlds2D>().map(|worlds| {
                worlds
                    .iter()
                    .flat_map(|(_, physics_world)| physics_world.trigger_events().iter().cloned())
                    .collect::<Vec<TriggerEvent2D>>()
            })
        },
        |event: &TriggerEvent2D| (event.entity_a, event.entity_b, event.kind as u8),
        |entries| DispatchControlBatch::Trigger2D { entries },
    );
}

#[cfg(test)]
#[path = "tests/dispatch.rs"]
mod tests;

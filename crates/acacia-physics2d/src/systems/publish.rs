//! Drain `PhysicsWorld2D::pending_*_events` into the ECS event streams.
//! Runs at the end of `FixedUpdate` in its own system set
//! (`PhysicsPublishEvents2D`) so consumers using `EventReader<>` see events
//! after the physics step completes.

use acacia_ecs::World;
use acacia_ecs::system::param::{EventWriter, ResMut};

use crate::events::{CollisionEvent2D, JointBreakEvent2D, TriggerEvent2D};
use crate::resources::PhysicsWorlds2D;

pub fn physics_publish_events_2d(
    mut worlds: ResMut<PhysicsWorlds2D>,
    mut collision_writer: EventWriter<CollisionEvent2D>,
    mut trigger_writer: EventWriter<TriggerEvent2D>,
    mut joint_break_writer: EventWriter<JointBreakEvent2D>,
) {
    for (_, w) in worlds.iter_mut() {
        for ev in w.drain_collision_events_iter() {
            collision_writer.send(ev);
        }
        for ev in w.drain_trigger_events_iter() {
            trigger_writer.send(ev);
        }
        for ev in w.drain_joint_break_events_iter() {
            joint_break_writer.send(ev);
        }
    }
}

/// `&mut World` variant for `App::physics2d_simulate(dt)`. Drains every
/// world's pending events and publishes via `World::send_event`. Without
/// this, Script-mode users would never see events reach `EventReader<>`.
pub fn publish_2d_exclusive(world: &mut World) {
    let collision_events: Vec<CollisionEvent2D> = {
        let worlds = world.resource_mut::<PhysicsWorlds2D>();
        worlds
            .iter_mut()
            .flat_map(|(_, w)| w.drain_collision_events().into_iter())
            .collect()
    };
    let trigger_events: Vec<TriggerEvent2D> = {
        let worlds = world.resource_mut::<PhysicsWorlds2D>();
        worlds
            .iter_mut()
            .flat_map(|(_, w)| w.drain_trigger_events().into_iter())
            .collect()
    };
    let joint_break_events: Vec<JointBreakEvent2D> = {
        let worlds = world.resource_mut::<PhysicsWorlds2D>();
        worlds
            .iter_mut()
            .flat_map(|(_, w)| w.drain_joint_break_events().into_iter())
            .collect()
    };
    for ev in collision_events {
        world.send_event(ev);
    }
    for ev in trigger_events {
        world.send_event(ev);
    }
    for ev in joint_break_events {
        world.send_event(ev);
    }
}

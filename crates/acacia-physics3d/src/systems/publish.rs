//! Drain `PhysicsWorld3D`'s pending event buffers into the ECS event streams.
//! Runs at the end of `FixedUpdate` in its own system set
//! (`PhysicsPublishEvents3D`) so consumers using `EventReader<>` see events
//! after the physics step completes.

use acacia_ecs::system::param::{EventWriter, ResMut};

use crate::events::{CollisionEvent3D, JointBrokenEvent3D, TriggerEvent3D};
use crate::resources::PhysicsWorld3D;

pub fn physics_publish_events_3d(
    mut physics_world: ResMut<PhysicsWorld3D>,
    mut collision_writer: EventWriter<CollisionEvent3D>,
    mut trigger_writer: EventWriter<TriggerEvent3D>,
    mut joint_broken_writer: EventWriter<JointBrokenEvent3D>,
) {
    for ev in physics_world.drain_collision_events() {
        collision_writer.send(ev);
    }
    for ev in physics_world.drain_trigger_events() {
        trigger_writer.send(ev);
    }
    for ev in physics_world.drain_joint_broken_events() {
        joint_broken_writer.send(ev);
    }
}

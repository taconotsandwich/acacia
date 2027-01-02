use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector3};

use super::{ParticleCollisionEvent3D, ParticleDeathEvent3D, ParticleSystemFinishedEvent3D};

#[test]
fn events_keep_their_3d_vectors_and_emitter() {
    let emitter = Entity::new(7, 1);
    let other = Entity::new(9, 2);
    let death = ParticleDeathEvent3D::new(emitter, Vector3::new(1.0, 2.0, 3.0), -Vector3::UNIT_Y, 2.5);
    assert_eq!(death.emitter, emitter);
    assert_eq!(death.position, Vector3::new(1.0, 2.0, 3.0));
    assert_eq!(death.velocity, -Vector3::UNIT_Y);
    assert_eq!(death.lifetime, 2.5);

    let hit = ParticleCollisionEvent3D::new(emitter, Vector3::new(4.0, 5.0, 6.0), Vector3::UNIT_Y, Some(other));
    assert_eq!(hit.emitter, emitter);
    assert_eq!(hit.position, Vector3::new(4.0, 5.0, 6.0));
    assert_eq!(hit.normal, Vector3::UNIT_Y);
    assert_eq!(hit.collided_node, Some(other));
    assert_eq!(
        ParticleCollisionEvent3D::new(emitter, Vector3::ZERO, Vector3::UNIT_Y, None).collided_node,
        None
    );
    assert_eq!(ParticleSystemFinishedEvent3D::new(emitter).emitter, emitter);
}

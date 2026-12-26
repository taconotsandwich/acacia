use acacia_core::Entity;
use glam::Vec3;

use super::{ParticleCollisionEvent3D, ParticleDeathEvent3D, ParticleSystemFinishedEvent3D};

#[test]
fn events_keep_their_3d_vectors_and_emitter() {
    let emitter = Entity::new(7, 1);
    let other = Entity::new(9, 2);
    let death = ParticleDeathEvent3D::new(emitter, Vec3::new(1.0, 2.0, 3.0), Vec3::NEG_Y, 2.5);
    assert_eq!(death.emitter, emitter);
    assert_eq!(death.position, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(death.velocity, Vec3::NEG_Y);
    assert_eq!(death.lifetime, 2.5);

    let hit = ParticleCollisionEvent3D::new(emitter, Vec3::new(4.0, 5.0, 6.0), Vec3::Y, Some(other));
    assert_eq!(hit.emitter, emitter);
    assert_eq!(hit.position, Vec3::new(4.0, 5.0, 6.0));
    assert_eq!(hit.normal, Vec3::Y);
    assert_eq!(hit.collided_node, Some(other));
    assert_eq!(
        ParticleCollisionEvent3D::new(emitter, Vec3::ZERO, Vec3::Y, None).collided_node,
        None
    );
    assert_eq!(ParticleSystemFinishedEvent3D::new(emitter).emitter, emitter);
}

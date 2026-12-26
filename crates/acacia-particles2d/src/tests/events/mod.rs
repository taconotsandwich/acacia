use acacia_core::Entity;
use glam::Vec2;

use super::{ParticleCollisionEvent2D, ParticleDeathEvent2D, ParticleSystemFinishedEvent2D};

#[test]
fn events_name_their_emitter_in_two_dimensions() {
    let emitter = Entity::new(7, 1);
    let other = Entity::new(9, 2);
    let death = ParticleDeathEvent2D::new(emitter, Vec2::new(1.0, 2.0), Vec2::NEG_Y, 2.5);
    assert_eq!(death.emitter, emitter);
    assert_eq!(death.position, Vec2::new(1.0, 2.0));
    assert_eq!(death.velocity, Vec2::NEG_Y);
    assert_eq!(death.lifetime, 2.5);

    let hit = ParticleCollisionEvent2D::new(emitter, Vec2::new(3.0, 4.0), Vec2::Y, Some(other));
    assert_eq!(hit.emitter, emitter);
    assert_eq!(hit.position, Vec2::new(3.0, 4.0));
    assert_eq!(hit.normal, Vec2::Y);
    assert_eq!(hit.collided_node, Some(other));
    assert_eq!(
        ParticleCollisionEvent2D::new(emitter, Vec2::ZERO, Vec2::Y, None).collided_node,
        None
    );
    assert_eq!(ParticleSystemFinishedEvent2D::new(emitter).emitter, emitter);
}

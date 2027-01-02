use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector2};

use super::{ParticleCollisionEvent2D, ParticleDeathEvent2D, ParticleSystemFinishedEvent2D};

#[test]
fn events_name_their_emitter_in_two_dimensions() {
    let emitter = Entity::new(7, 1);
    let other = Entity::new(9, 2);
    let death = ParticleDeathEvent2D::new(emitter, Vector2::new(1.0, 2.0), -Vector2::UNIT_Y, 2.5);
    assert_eq!(death.emitter, emitter);
    assert_eq!(death.position, Vector2::new(1.0, 2.0));
    assert_eq!(death.velocity, -Vector2::UNIT_Y);
    assert_eq!(death.lifetime, 2.5);

    let hit = ParticleCollisionEvent2D::new(emitter, Vector2::new(3.0, 4.0), Vector2::UNIT_Y, Some(other));
    assert_eq!(hit.emitter, emitter);
    assert_eq!(hit.position, Vector2::new(3.0, 4.0));
    assert_eq!(hit.normal, Vector2::UNIT_Y);
    assert_eq!(hit.collided_node, Some(other));
    assert_eq!(
        ParticleCollisionEvent2D::new(emitter, Vector2::ZERO, Vector2::UNIT_Y, None).collided_node,
        None
    );
    assert_eq!(ParticleSystemFinishedEvent2D::new(emitter).emitter, emitter);
}

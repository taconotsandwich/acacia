use std::fmt::Debug;

use super::ParticleDimension;
use acacia_core::Entity;
use acacia_ecs::Event;
use glam::Vec3;

/// The event records a concrete particle system stores and publishes.
pub trait ParticleEvents: Debug + Clone + Send + Sync + 'static {
    type Death: Event + Debug + Copy;
    type Collision: Event + Debug + Copy;
    type Finished: Event;

    fn death(position: Vec3, velocity: Vec3, lifetime: f32) -> Self::Death;
    fn collision(position: Vec3, normal: Vec3, collided: Option<Entity>) -> Self::Collision;
    fn death_vectors(event: &Self::Death) -> (Vec3, Vec3);
    fn collision_vectors(event: &Self::Collision) -> (Vec3, Vec3);
    fn name_death(event: &mut Self::Death, emitter: Entity, dimension: ParticleDimension);
    fn name_collision(event: &mut Self::Collision, emitter: Entity, dimension: ParticleDimension);
    fn finished(emitter: Entity, dimension: ParticleDimension) -> Self::Finished;
}

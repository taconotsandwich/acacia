use acacia_core::Entity;
use acacia_ecs::Event;
use acacia_vfx::ParticleDimension;
use acacia_vfx::unstable::component_kit::ParticleEvents;
use glam::{Vec2, Vec3};

/// A particle's final world-space state when its lifetime ends.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ParticleDeathEvent2D {
    pub emitter: Entity,
    pub position: Vec2,
    pub velocity: Vec2,
    pub lifetime: f32,
}

impl Event for ParticleDeathEvent2D {}

impl ParticleDeathEvent2D {
    pub fn new(emitter: Entity, position: Vec2, velocity: Vec2, lifetime: f32) -> Self {
        Self {
            emitter,
            position,
            velocity,
            lifetime,
        }
    }
}

/// A world-space contact captured by a 2D particle system.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ParticleCollisionEvent2D {
    pub emitter: Entity,
    pub position: Vec2,
    pub normal: Vec2,
    pub collided: Option<Entity>,
}

impl Event for ParticleCollisionEvent2D {}

impl ParticleCollisionEvent2D {
    pub fn new(emitter: Entity, position: Vec2, normal: Vec2, collided: Option<Entity>) -> Self {
        Self {
            emitter,
            position,
            normal,
            collided,
        }
    }
}

/// A 2D emitter whose emission and last particle have finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ParticleSystemFinishedEvent2D {
    pub emitter: Entity,
}

impl Event for ParticleSystemFinishedEvent2D {}

impl ParticleSystemFinishedEvent2D {
    pub fn new(emitter: Entity) -> Self {
        Self { emitter }
    }
}

#[derive(Debug, Clone)]
pub struct ParticleEvents2D;

impl ParticleEvents for ParticleEvents2D {
    type Death = ParticleDeathEvent2D;
    type Collision = ParticleCollisionEvent2D;
    type Finished = ParticleSystemFinishedEvent2D;

    fn death(position: Vec3, velocity: Vec3, lifetime: f32) -> Self::Death {
        ParticleDeathEvent2D::new(
            Entity::PLACEHOLDER,
            position.truncate(),
            velocity.truncate(),
            lifetime,
        )
    }

    fn collision(position: Vec3, normal: Vec3, collided: Option<Entity>) -> Self::Collision {
        ParticleCollisionEvent2D::new(
            Entity::PLACEHOLDER,
            position.truncate(),
            normal.truncate(),
            collided,
        )
    }

    fn death_vectors(event: &Self::Death) -> (Vec3, Vec3) {
        (event.position.extend(0.0), event.velocity.extend(0.0))
    }

    fn collision_vectors(event: &Self::Collision) -> (Vec3, Vec3) {
        (event.position.extend(0.0), event.normal.extend(0.0))
    }

    fn name_death(event: &mut Self::Death, emitter: Entity, _: ParticleDimension) {
        event.emitter = emitter;
    }

    fn name_collision(event: &mut Self::Collision, emitter: Entity, _: ParticleDimension) {
        event.emitter = emitter;
    }

    fn finished(emitter: Entity, _: ParticleDimension) -> Self::Finished {
        ParticleSystemFinishedEvent2D::new(emitter)
    }
}

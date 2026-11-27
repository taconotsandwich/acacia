use acacia_core::Entity;
use acacia_ecs::Event;
use acacia_vfx::ParticleDimension;
use acacia_vfx::unstable::component_kit::ParticleEvents;
use glam::Vec3;

/// A particle's final world-space state when its lifetime ends.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ParticleDeathEvent3D {
    pub emitter: Entity,
    pub position: Vec3,
    pub velocity: Vec3,
    pub lifetime: f32,
}

impl Event for ParticleDeathEvent3D {}

impl ParticleDeathEvent3D {
    pub fn new(emitter: Entity, position: Vec3, velocity: Vec3, lifetime: f32) -> Self {
        Self {
            emitter,
            position,
            velocity,
            lifetime,
        }
    }
}

/// A world-space contact captured by a 3D particle system.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ParticleCollisionEvent3D {
    pub emitter: Entity,
    pub position: Vec3,
    pub normal: Vec3,
    pub collided: Option<Entity>,
}

impl Event for ParticleCollisionEvent3D {}

impl ParticleCollisionEvent3D {
    pub fn new(emitter: Entity, position: Vec3, normal: Vec3, collided: Option<Entity>) -> Self {
        Self {
            emitter,
            position,
            normal,
            collided,
        }
    }
}

/// A 3D emitter whose emission and last particle have finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ParticleSystemFinishedEvent3D {
    pub emitter: Entity,
}

impl Event for ParticleSystemFinishedEvent3D {}

impl ParticleSystemFinishedEvent3D {
    pub fn new(emitter: Entity) -> Self {
        Self { emitter }
    }
}

#[derive(Debug, Clone)]
pub struct ParticleEvents3D;

impl ParticleEvents for ParticleEvents3D {
    type Death = ParticleDeathEvent3D;
    type Collision = ParticleCollisionEvent3D;
    type Finished = ParticleSystemFinishedEvent3D;

    fn death(position: Vec3, velocity: Vec3, lifetime: f32) -> Self::Death {
        ParticleDeathEvent3D::new(Entity::PLACEHOLDER, position, velocity, lifetime)
    }

    fn collision(position: Vec3, normal: Vec3, collided: Option<Entity>) -> Self::Collision {
        ParticleCollisionEvent3D::new(Entity::PLACEHOLDER, position, normal, collided)
    }

    fn death_vectors(event: &Self::Death) -> (Vec3, Vec3) {
        (event.position, event.velocity)
    }

    fn collision_vectors(event: &Self::Collision) -> (Vec3, Vec3) {
        (event.position, event.normal)
    }

    fn name_death(event: &mut Self::Death, emitter: Entity, _: ParticleDimension) {
        event.emitter = emitter;
    }

    fn name_collision(event: &mut Self::Collision, emitter: Entity, _: ParticleDimension) {
        event.emitter = emitter;
    }

    fn finished(emitter: Entity, _: ParticleDimension) -> Self::Finished {
        ParticleSystemFinishedEvent3D::new(emitter)
    }
}

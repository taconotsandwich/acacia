use crate::ParticleDimension;
use crate::events::kit::ParticleEvents;
use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector3};
use acacia_ecs::Event;

/// Emitted when a particle reaches the end of its lifetime and is removed.
///
/// Captured in the kill pass (before the buffer swap-remove) so `position` and
/// `velocity` are the particle's final simulated values for the frame.
/// `lifetime` is the particle's *total* lifetime (not its age at death, which is
/// `>= lifetime`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TestDeathEvent {
    /// The emitter's entity ([`Entity::PLACEHOLDER`] for an emitter stepped
    /// outside the engine's simulate systems).
    pub emitter: Entity,
    /// Which kind of emitter it is.
    pub dimension: ParticleDimension,
    /// World-space position of the particle at death.
    pub position: Vector3,
    /// World-space velocity of the particle at death.
    pub velocity: Vector3,
    /// The particle's total lifetime in seconds.
    pub lifetime: f32,
}

impl Event for TestDeathEvent {}

impl TestDeathEvent {
    /// A death at `position`; the step names the emitter afterwards.
    pub(crate) fn new(position: Vector3, velocity: Vector3, lifetime: f32) -> Self {
        Self {
            emitter: Entity::PLACEHOLDER,
            dimension: ParticleDimension::D3,
            position,
            velocity,
            lifetime,
        }
    }
}

/// Emitted when a particle penetrates a collider.
///
/// Only the CPU backend raises collision events. The collided [`Entity`] is
/// `None` when the collision source cannot attribute the hit to a specific
/// entity (e.g. a heightfield or an unowned static collider).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TestCollisionEvent {
    /// The emitter's entity ([`Entity::PLACEHOLDER`] for an emitter stepped
    /// outside the engine's simulate systems).
    pub emitter: Entity,
    /// Which kind of emitter it is.
    pub dimension: ParticleDimension,
    /// World-space contact point.
    pub position: Vector3,
    /// World-space surface normal at the contact point.
    pub normal: Vector3,
    /// The entity the particle collided with, if known.
    pub collided_node: Option<Entity>,
}

impl Event for TestCollisionEvent {}

impl TestCollisionEvent {
    /// A contact at `position`; the step names the emitter afterwards.
    pub(crate) fn new(position: Vector3, normal: Vector3, collided_node: Option<Entity>) -> Self {
        Self {
            emitter: Entity::PLACEHOLDER,
            dimension: ParticleDimension::D3,
            position,
            normal,
            collided_node,
        }
    }
}

/// Emitted when an emitter finishes: it reached
/// [`Stopped`](crate::emitter::ParticleSystemState::Stopped) on its own because its
/// emission ended (or it was stopped with
/// [`ParticleStopBehavior::StopEmitting`](crate::emitter::control::ParticleStopBehavior::StopEmitting))
/// and its last particle died. An immediate stop that clears the particles
/// does not finish the emitter this way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TestFinishedEvent {
    /// The emitter's entity.
    pub emitter: Entity,
    /// Which kind of emitter it is.
    pub dimension: ParticleDimension,
}

impl Event for TestFinishedEvent {}

impl TestFinishedEvent {
    pub(crate) fn new(emitter: Entity, dimension: ParticleDimension) -> Self {
        Self { emitter, dimension }
    }
}

#[derive(Debug, Clone)]
pub struct TestEvents;

impl ParticleEvents for TestEvents {
    type Death = TestDeathEvent;
    type Collision = TestCollisionEvent;
    type Finished = TestFinishedEvent;

    fn death(position: Vector3, velocity: Vector3, lifetime: f32) -> Self::Death {
        TestDeathEvent::new(position, velocity, lifetime)
    }

    fn collision(position: Vector3, normal: Vector3, collided: Option<Entity>) -> Self::Collision {
        TestCollisionEvent::new(position, normal, collided)
    }

    fn death_vectors(event: &Self::Death) -> (Vector3, Vector3) {
        (event.position, event.velocity)
    }

    fn collision_vectors(event: &Self::Collision) -> (Vector3, Vector3) {
        (event.position, event.normal)
    }

    fn death_meta(event: &Self::Death) -> (Entity, f32) {
        (event.emitter, event.lifetime)
    }

    fn collision_meta(event: &Self::Collision) -> (Entity, Option<Entity>) {
        (event.emitter, event.collided_node)
    }

    fn name_death(event: &mut Self::Death, emitter: Entity, dimension: ParticleDimension) {
        event.emitter = emitter;
        event.dimension = dimension;
    }

    fn name_collision(event: &mut Self::Collision, emitter: Entity, dimension: ParticleDimension) {
        event.emitter = emitter;
        event.dimension = dimension;
    }

    fn finished(emitter: Entity, dimension: ParticleDimension) -> Self::Finished {
        TestFinishedEvent::new(emitter, dimension)
    }
}

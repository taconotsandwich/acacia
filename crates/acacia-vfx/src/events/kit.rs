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
    fn death_meta(event: &Self::Death) -> (Entity, f32);
    fn collision_meta(event: &Self::Collision) -> (Entity, Option<Entity>);
    fn name_death(event: &mut Self::Death, emitter: Entity, dimension: ParticleDimension);
    fn name_collision(event: &mut Self::Collision, emitter: Entity, dimension: ParticleDimension);
    fn finished(emitter: Entity, dimension: ParticleDimension) -> Self::Finished;
}

/// Defines the concrete death, collision, finished events and [`ParticleEvents`]
/// carrier type for one dimension (`Vec2` or `Vec3`).
#[doc(hidden)]
#[macro_export]
macro_rules! define_particle_events {
    (
        vec = $vec:ty,
        dim = $dim:literal,
        death = $death:ident,
        collision = $collision:ident,
        finished = $finished:ident,
        events = $events:ident
    ) => {
        /// A particle's final world-space state when its lifetime ends.
        #[derive(Debug, Clone, Copy, PartialEq)]
        #[non_exhaustive]
        pub struct $death {
            pub emitter: Entity,
            pub position: $vec,
            pub velocity: $vec,
            pub lifetime: f32,
        }

        impl Event for $death {}

        impl $death {
            pub fn new(emitter: Entity, position: $vec, velocity: $vec, lifetime: f32) -> Self {
                Self {
                    emitter,
                    position,
                    velocity,
                    lifetime,
                }
            }
        }

        /// A world-space contact captured by a particle system.
        #[derive(Debug, Clone, Copy, PartialEq)]
        #[non_exhaustive]
        pub struct $collision {
            pub emitter: Entity,
            pub position: $vec,
            pub normal: $vec,
            pub collided_node: Option<Entity>,
        }

        impl Event for $collision {}

        impl $collision {
            pub fn new(emitter: Entity, position: $vec, normal: $vec, collided_node: Option<Entity>) -> Self {
                Self {
                    emitter,
                    position,
                    normal,
                    collided_node,
                }
            }
        }

        #[doc = concat!("A ", $dim, " emitter whose emission and last particle have finished.")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub struct $finished {
            pub emitter: Entity,
        }

        impl Event for $finished {}

        impl $finished {
            pub fn new(emitter: Entity) -> Self {
                Self { emitter }
            }
        }

        #[derive(Debug, Clone)]
        pub struct $events;

        impl $crate::unstable::component_kit::ParticleEvents for $events {
            type Death = $death;
            type Collision = $collision;
            type Finished = $finished;

            fn death(position: glam::Vec3, velocity: glam::Vec3, lifetime: f32) -> Self::Death {
                $death::new(
                    Entity::PLACEHOLDER,
                    <$vec as $crate::unstable::component_kit::ParticleVec>::from_vec3(position),
                    <$vec as $crate::unstable::component_kit::ParticleVec>::from_vec3(velocity),
                    lifetime,
                )
            }

            fn collision(position: glam::Vec3, normal: glam::Vec3, collided: Option<Entity>) -> Self::Collision {
                $collision::new(
                    Entity::PLACEHOLDER,
                    <$vec as $crate::unstable::component_kit::ParticleVec>::from_vec3(position),
                    <$vec as $crate::unstable::component_kit::ParticleVec>::from_vec3(normal),
                    collided,
                )
            }

            fn death_vectors(event: &Self::Death) -> (glam::Vec3, glam::Vec3) {
                (
                    <$vec as $crate::unstable::component_kit::ParticleVec>::to_vec3(event.position),
                    <$vec as $crate::unstable::component_kit::ParticleVec>::to_vec3(event.velocity),
                )
            }

            fn collision_vectors(event: &Self::Collision) -> (glam::Vec3, glam::Vec3) {
                (
                    <$vec as $crate::unstable::component_kit::ParticleVec>::to_vec3(event.position),
                    <$vec as $crate::unstable::component_kit::ParticleVec>::to_vec3(event.normal),
                )
            }

            fn death_meta(event: &Self::Death) -> (Entity, f32) {
                (event.emitter, event.lifetime)
            }

            fn collision_meta(event: &Self::Collision) -> (Entity, Option<Entity>) {
                (event.emitter, event.collided_node)
            }

            fn name_death(event: &mut Self::Death, emitter: Entity, _: $crate::ParticleDimension) {
                event.emitter = emitter;
            }

            fn name_collision(event: &mut Self::Collision, emitter: Entity, _: $crate::ParticleDimension) {
                event.emitter = emitter;
            }

            fn finished(emitter: Entity, _: $crate::ParticleDimension) -> Self::Finished {
                $finished::new(emitter)
            }
        }
    };
}

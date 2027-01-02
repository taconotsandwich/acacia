use std::fmt::Debug;

use super::ParticleDimension;
use acacia_core::{Entity, Vector3};
use acacia_ecs::Event;

/// The event records a concrete particle system stores and publishes.
pub trait ParticleEvents: Debug + Clone + Send + Sync + 'static {
    type Death: Event + Debug + Copy;
    type Collision: Event + Debug + Copy;
    type Finished: Event;

    fn death(position: Vector3, velocity: Vector3, lifetime: f32) -> Self::Death;
    fn collision(position: Vector3, normal: Vector3, collided: Option<Entity>) -> Self::Collision;
    fn death_vectors(event: &Self::Death) -> (Vector3, Vector3);
    fn collision_vectors(event: &Self::Collision) -> (Vector3, Vector3);
    fn death_meta(event: &Self::Death) -> (Entity, f32);
    fn collision_meta(event: &Self::Collision) -> (Entity, Option<Entity>);
    fn name_death(event: &mut Self::Death, emitter: Entity, dimension: ParticleDimension);
    fn name_collision(event: &mut Self::Collision, emitter: Entity, dimension: ParticleDimension);
    fn finished(emitter: Entity, dimension: ParticleDimension) -> Self::Finished;
}

/// Defines the concrete death, collision, finished events and [`ParticleEvents`]
/// carrier type for one dimension (`Vector2` or `Vector3`).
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

        impl $crate::engine::component_kit::ParticleEvents for $events {
            type Death = $death;
            type Collision = $collision;
            type Finished = $finished;

            fn death(position: acacia_core::Vector3, velocity: acacia_core::Vector3, lifetime: f32) -> Self::Death {
                $death::new(
                    <Entity as acacia_core::engine::EntityBits>::PLACEHOLDER,
                    <$vec as $crate::engine::component_kit::ParticleVec>::from_vec3(position),
                    <$vec as $crate::engine::component_kit::ParticleVec>::from_vec3(velocity),
                    lifetime,
                )
            }

            fn collision(
                position: acacia_core::Vector3,
                normal: acacia_core::Vector3,
                collided: Option<Entity>,
            ) -> Self::Collision {
                $collision::new(
                    <Entity as acacia_core::engine::EntityBits>::PLACEHOLDER,
                    <$vec as $crate::engine::component_kit::ParticleVec>::from_vec3(position),
                    <$vec as $crate::engine::component_kit::ParticleVec>::from_vec3(normal),
                    collided,
                )
            }

            fn death_vectors(event: &Self::Death) -> (acacia_core::Vector3, acacia_core::Vector3) {
                (
                    <$vec as $crate::engine::component_kit::ParticleVec>::to_vec3(event.position),
                    <$vec as $crate::engine::component_kit::ParticleVec>::to_vec3(event.velocity),
                )
            }

            fn collision_vectors(event: &Self::Collision) -> (acacia_core::Vector3, acacia_core::Vector3) {
                (
                    <$vec as $crate::engine::component_kit::ParticleVec>::to_vec3(event.position),
                    <$vec as $crate::engine::component_kit::ParticleVec>::to_vec3(event.normal),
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

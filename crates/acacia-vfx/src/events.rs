//! Particle lifecycle events and their opt-in configuration.
//!
//! Three events are defined:
//!
//! - [`ParticleDeathEvent`] — emitted when a particle reaches the end of its
//!   lifetime (`age >= lifetime`) and is removed. Carries the dying particle's
//!   last position, velocity, and (total) lifetime.
//! - [`ParticleCollisionEvent`] — emitted when a particle's swept segment hits a
//!   collider. Carries the contact position, surface normal, and the collided
//!   entity (if known).
//! - [`ParticleSystemFinishedEvent`] — emitted when an emitter finishes: its
//!   emission ended and its last particle died.
//!
//! Each names the emitter it came from ([`emitter`](ParticleDeathEvent::emitter))
//! and that emitter's [`ParticleDimension`].
//!
//! Both events store their vectors as [`Vec3`]. Emitters are dimension-specific
//! (3D `Vec3` / 2D `Vec2`); the 2D simulate path promotes its `Vec2` data to
//! `Vec3` (`z = 0`) via [`ParticleVec::to_vec3`](crate::buffer::ParticleVec)
//! when capturing an event, so a single event type serves both dimensions.
//!
//! ## Zero overhead when disabled
//!
//! Events are **disabled by default** ([`EventConfig::default`] is all-off). The
//! hot kill path ([`kill_expired`](crate::kill::kill_expired)) never allocates
//! or records anything; only when [`EventConfig::death`] is set does the
//! simulate step switch to
//! [`kill_expired_with_events`](crate::kill::kill_expired_with_events), which
//! captures each dying particle *before* the swap-remove.
//!
//! The swept collision query is likewise off until something asks for it. Two
//! independent opt-ins can: [`EventConfig::collision`] (publish the hit) and
//! [`CollisionConfig::response`] (bounce the particle off it). They share one
//! query per particle per step, configured by [`CollisionConfig`].
//!
//! ## Publishing
//!
//! The generic simulate core cannot name the concrete `Event` type for both
//! dimensions, so captured events are drained into per-emitter runtime buffers
//! (see
//! [`CpuParticleSystem3D::death_events`](crate::emitter::CpuParticleSystem3D::death_events)
//! and
//! [`CpuParticleSystem3D::collision_events`](crate::emitter::CpuParticleSystem3D::collision_events)).
//! The ECS simulate systems (`particle_simulate_3d` /
//! `particle_simulate_2d`) then forward
//! those buffers into event writers, so both the in-place buffers and the engine
//! event bus see the same events.

use acacia_core::Entity;
use acacia_ecs::Event;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Which dimension of particle system an event came from.
///
/// The discriminants match the engine's FFI dimension codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
#[non_exhaustive]
pub enum ParticleDimension {
    /// A `CpuParticleSystem2D` or `GpuParticleSystem2D`.
    D2 = 1,
    /// A `CpuParticleSystem3D` or `GpuParticleSystem3D`.
    D3 = 2,
}

/// Emitted when a particle reaches the end of its lifetime and is removed.
///
/// Captured in the kill pass (before the buffer swap-remove) so `position` and
/// `velocity` are the particle's final simulated values for the frame.
/// `lifetime` is the particle's *total* lifetime (not its age at death, which is
/// `>= lifetime`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ParticleDeathEvent {
    /// The emitter's entity ([`Entity::PLACEHOLDER`] for an emitter stepped
    /// outside the engine's simulate systems).
    pub emitter: Entity,
    /// Which kind of emitter it is.
    pub dimension: ParticleDimension,
    /// World-space position of the particle at death.
    pub position: Vec3,
    /// World-space velocity of the particle at death.
    pub velocity: Vec3,
    /// The particle's total lifetime in seconds.
    pub lifetime: f32,
}

impl Event for ParticleDeathEvent {}

impl ParticleDeathEvent {
    /// A death at `position`; the step names the emitter afterwards.
    pub(crate) fn new(position: Vec3, velocity: Vec3, lifetime: f32) -> Self {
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
/// CPU-only in Phase 1 (see the spec). The collided [`Entity`] is `None` when
/// the collision source cannot attribute the hit to a specific entity (e.g. a
/// heightfield or an unowned static collider).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ParticleCollisionEvent {
    /// The emitter's entity ([`Entity::PLACEHOLDER`] for an emitter stepped
    /// outside the engine's simulate systems).
    pub emitter: Entity,
    /// Which kind of emitter it is.
    pub dimension: ParticleDimension,
    /// World-space contact point.
    pub position: Vec3,
    /// World-space surface normal at the contact point.
    pub normal: Vec3,
    /// The entity the particle collided with, if known.
    pub collided: Option<Entity>,
}

impl Event for ParticleCollisionEvent {}

impl ParticleCollisionEvent {
    /// A contact at `position`; the step names the emitter afterwards.
    pub(crate) fn new(position: Vec3, normal: Vec3, collided: Option<Entity>) -> Self {
        Self {
            emitter: Entity::PLACEHOLDER,
            dimension: ParticleDimension::D3,
            position,
            normal,
            collided,
        }
    }
}

/// Emitted when an emitter finishes: it reached
/// [`Stopped`](crate::emitter::EmitterState::Stopped) on its own because its
/// emission ended (or it was stopped with
/// [`StopBehavior::StopEmitting`](crate::emitter::StopBehavior::StopEmitting))
/// and its last particle died. An immediate stop that clears the particles
/// does not finish the emitter this way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ParticleSystemFinishedEvent {
    /// The emitter's entity.
    pub emitter: Entity,
    /// Which kind of emitter it is.
    pub dimension: ParticleDimension,
}

impl Event for ParticleSystemFinishedEvent {}

impl ParticleSystemFinishedEvent {
    pub(crate) fn new(emitter: Entity, dimension: ParticleDimension) -> Self {
        Self { emitter, dimension }
    }
}

/// Per-emitter opt-in for particle events (stored on [`ParticleEffect`]).
///
/// All flags default to `false` so an effect that does not use events pays
/// nothing: the simulate step keeps the allocation-free kill path and never
/// queries a collision provider.
///
/// [`ParticleEffect`]: crate::effect::ParticleEffect
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct EventConfig {
    /// Emit a [`ParticleDeathEvent`] for every particle that dies of old age.
    #[serde(default)]
    pub death: bool,
    /// Emit [`ParticleCollisionEvent`]s for the contacts [`CollisionConfig`]
    /// finds (world contacts need the `physics-2d` / `physics-3d` feature and
    /// a physics world).
    ///
    /// The mask the query runs under lives on [`CollisionConfig::layers`], with
    /// the query it filters, because the same query also drives the collision
    /// response.
    #[serde(default)]
    pub collision: bool,
}

impl EventConfig {
    /// Whether any event is enabled (used to skip event bookkeeping entirely).
    #[inline]
    pub fn any(&self) -> bool {
        self.death || self.collision
    }
}

/// Every physics layer: the default mask for the swept collision query.
fn all_layers() -> u32 {
    u32::MAX
}

/// A fully elastic bounce: the default restitution.
fn default_bounce() -> f32 {
    1.0
}

/// The swept collision query and the physical response applied at each contact
/// (stored on [`ParticleEffect`]).
///
/// Kept apart from [`EventConfig`] because one contact has two independent
/// consumers: publishing a [`ParticleCollisionEvent`]
/// ([`EventConfig::collision`]) and bouncing the particle off the surface
/// ([`response`](CollisionConfig::response)). Either alone runs the query, both together
/// run it once. The layer mask therefore belongs here, with the query it
/// filters, rather than beside the event opt-in.
///
/// [`ParticleEffect`]: crate::effect::ParticleEffect
/// What particles collide with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum CollisionMode {
    /// Nothing: particles pass through everything.
    #[default]
    None,
    /// The physics world, through swept ray queries (CPU backend). Hits
    /// report the collider they struck.
    World,
    /// The scene depth buffer (GPU backend): cheap, but only what the camera
    /// sees, and hits carry no collider.
    Depth,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct CollisionConfig {
    /// What particles collide with. `None` (the default) runs no query, so
    /// neither the response nor collision events happen.
    #[serde(default)]
    pub mode: CollisionMode,
    /// Bounce and dampen particles at each contact.
    ///
    /// `false` (the default) leaves the particle's motion untouched: it passes
    /// through the geometry, and only the event (if enabled) records the hit.
    #[serde(default)]
    pub response: bool,
    /// Restitution applied to the velocity component along the contact normal.
    /// `1.0` (the default) reflects it fully — an elastic bounce that keeps the
    /// particle's speed; `0.0` cancels it, leaving only the tangential slide;
    /// above `1.0` the bounce adds energy.
    #[serde(default = "default_bounce")]
    pub bounce: f32,
    /// Fraction of the speed removed at each contact, clamped to `[0, 1]`.
    /// `0.0` (the default) keeps the reflected speed; `1.0` stops the particle
    /// at the contact point.
    #[serde(default)]
    pub dampen: f32,
    /// Fraction of the particle's total lifetime consumed at each contact,
    /// clamped to `[0, 1]`. `1.0` retires the particle on its first contact —
    /// the kill pass runs later in the same step — which is how a spark dies
    /// where it lands instead of piling up on the floor.
    #[serde(default)]
    pub lifetime_loss: f32,
    /// Physics layer mask for the swept query, defaulting to every layer. A
    /// mask of `0` matches no collider at all, so the particle passes through
    /// the world and neither events nor response ever fire.
    #[serde(default = "all_layers")]
    pub layers: u32,
}

impl Default for CollisionConfig {
    fn default() -> Self {
        Self {
            mode: CollisionMode::None,
            response: false,
            bounce: default_bounce(),
            dampen: 0.0,
            lifetime_loss: 0.0,
            layers: all_layers(),
        }
    }
}

/// A source of per-particle collisions for the simulate step.
///
/// A provider is handed a particle's previous and current position (a swept
/// segment) plus the configured layer mask and returns a
/// [`ParticleCollisionEvent`] when the segment hits a collider.
pub trait CollisionProvider {
    /// Test the swept segment `prev -> curr` against the physics world.
    ///
    /// `layers` is the emitter's [`CollisionConfig::layers`] mask. Returns
    /// `Some(event)` on the first hit along the segment, else `None`.
    fn raycast(&self, prev: Vec3, curr: Vec3, layers: u32) -> Option<ParticleCollisionEvent>;
}

/// The no-op [`CollisionProvider`]: never reports a collision.
///
/// Used by unit tests and by callers that explicitly want collision-free
/// simulation.
#[derive(Debug, Clone, Copy, Default)]
#[cfg(test)]
pub struct NoCollisions;

#[cfg(test)]
impl CollisionProvider for NoCollisions {
    #[inline]
    fn raycast(&self, _prev: Vec3, _curr: Vec3, _layers: u32) -> Option<ParticleCollisionEvent> {
        None
    }
}

#[cfg(test)]
#[path = "tests/events/mod.rs"]
mod tests;

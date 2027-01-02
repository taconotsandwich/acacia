//! Particle event configuration and world-space simulation records.
//!
//! Event capture and swept collision queries remain opt-in through
//! [`EventConfig`] and [`CollisionConfig`].

pub(crate) mod kit;

/// A world-space swept-query contact, before a dimension creates its event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CollisionHit {
    pub position: acacia_core::Vector3,
    pub normal: acacia_core::Vector3,
    pub collided: Option<acacia_core::Entity>,
}

impl CollisionHit {
    pub fn new(
        position: acacia_core::Vector3,
        normal: acacia_core::Vector3,
        collided: Option<acacia_core::Entity>,
    ) -> Self {
        Self {
            position,
            normal,
            collided,
        }
    }
}

use acacia_core::Vector3;
use acacia_core::engine::EntityBits;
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
    /// Emit a death event for every particle that dies of old age.
    #[serde(default)]
    pub death: bool,
    /// Emit collision events for the contacts [`CollisionConfig`]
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
/// consumers: publishing a collision event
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
/// collision event when the segment hits a collider.
pub trait CollisionProvider {
    /// Test the swept segment `prev -> curr` against the physics world.
    ///
    /// `layers` is the emitter's [`CollisionConfig::layers`] mask. Returns
    /// `Some(event)` on the first hit along the segment, else `None`.
    fn raycast(&self, prev: Vector3, curr: Vector3, layers: u32) -> Option<CollisionHit>;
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
    fn raycast(&self, _prev: Vector3, _curr: Vector3, _layers: u32) -> Option<CollisionHit> {
        None
    }
}

#[cfg(test)]
#[path = "tests/events/mod.rs"]
mod tests;

/// Publish a particle death event into [`acacia_events::EngineEventQueue`].
pub fn publish_death_to_engine_queue(
    queue: &mut acacia_events::EngineEventQueue,
    dimension: ParticleDimension,
    emitter: acacia_core::Entity,
    position: acacia_core::Vector3,
    velocity: acacia_core::Vector3,
    lifetime: f32,
) {
    let event_id = match dimension {
        ParticleDimension::D2 => acacia_events::EventId::PARTICLE_DEATH_2D,
        ParticleDimension::D3 => acacia_events::EventId::PARTICLE_DEATH_3D,
    };
    queue.push(acacia_events::EventDraft {
        source_entity: emitter,
        f32_0: position.x,
        f32_1: position.y,
        f32_2: position.z,
        f32_3: velocity.x,
        f32_4: velocity.y,
        f32_5: velocity.z,
        f32_6: lifetime,
        ..acacia_events::EventDraft::new(event_id, acacia_events::EventPhase::End)
    });
}

/// Publish a particle collision event into [`acacia_events::EngineEventQueue`].
pub fn publish_collision_to_engine_queue(
    queue: &mut acacia_events::EngineEventQueue,
    dimension: ParticleDimension,
    emitter: acacia_core::Entity,
    position: acacia_core::Vector3,
    normal: acacia_core::Vector3,
    collided: Option<acacia_core::Entity>,
) {
    let event_id = match dimension {
        ParticleDimension::D2 => acacia_events::EventId::PARTICLE_COLLISION_2D,
        ParticleDimension::D3 => acacia_events::EventId::PARTICLE_COLLISION_3D,
    };
    queue.push(acacia_events::EventDraft {
        source_entity: emitter,
        target_entity: collided.unwrap_or(acacia_core::Entity::PLACEHOLDER),
        f32_0: position.x,
        f32_1: position.y,
        f32_2: position.z,
        f32_3: normal.x,
        f32_4: normal.y,
        f32_5: normal.z,
        ..acacia_events::EventDraft::new(event_id, acacia_events::EventPhase::End)
    });
}

/// Publish a particle system finished event into [`acacia_events::EngineEventQueue`].
pub fn publish_finished_to_engine_queue(
    queue: &mut acacia_events::EngineEventQueue,
    dimension: ParticleDimension,
    emitter: acacia_core::Entity,
) {
    let event_id = match dimension {
        ParticleDimension::D2 => acacia_events::EventId::PARTICLE_FINISHED_2D,
        ParticleDimension::D3 => acacia_events::EventId::PARTICLE_FINISHED_3D,
    };
    queue.push(acacia_events::EventDraft {
        source_entity: emitter,
        ..acacia_events::EventDraft::new(event_id, acacia_events::EventPhase::End)
    });
}

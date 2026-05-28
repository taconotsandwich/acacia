//! Particle lifecycle events and their opt-in configuration.
//!
//! Two events are defined, mirroring the particle spec §14:
//!
//! - [`ParticleDeathEvent`] — emitted when a particle reaches the end of its
//!   lifetime (`age >= lifetime`) and is removed. Carries the dying particle's
//!   last position, velocity, and (total) lifetime.
//! - [`ParticleCollisionEvent`] — emitted when a particle penetrates a collider.
//!   Carries the contact position, surface normal, and the collided entity (if
//!   known). Full per-particle raycasting against the physics world is a later
//!   unit; this crate defines the data path and a stub
//!   ([`CollisionProvider`]) so the simulate step can be fed collisions once a
//!   provider exists.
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
//! ## Publishing
//!
//! The generic simulate core cannot name the concrete `Event` type for both
//! dimensions, so captured death events are drained into a per-emitter
//! `Vec<ParticleDeathEvent>` runtime field (see
//! [`ParticleEmitter::take_death_events`](crate::emitter::ParticleEmitter::take_death_events)).
//! The ECS systems ([`particle_simulate_3d`](crate::simulate::particle_simulate_3d) /
//! [`particle_simulate_2d`](crate::simulate::particle_simulate_2d)) then forward
//! that buffer into an [`EventWriter<ParticleDeathEvent>`](acacia_ecs::EventWriter),
//! so both the in-place buffer and the engine event bus see the same events.

use acacia_core::Entity;
use acacia_ecs::Event;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Emitted when a particle reaches the end of its lifetime and is removed.
///
/// Captured in the kill pass (before the buffer swap-remove) so `position` and
/// `velocity` are the particle's final simulated values for the frame.
/// `lifetime` is the particle's *total* lifetime (not its age at death, which is
/// `>= lifetime`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleDeathEvent {
    /// World-space position of the particle at death.
    pub position: Vec3,
    /// World-space velocity of the particle at death.
    pub velocity: Vec3,
    /// The particle's total lifetime in seconds.
    pub lifetime: f32,
}

impl Event for ParticleDeathEvent {}

/// Emitted when a particle penetrates a collider.
///
/// CPU-only in Phase 1 (see the spec). The collided [`Entity`] is `None` when
/// the collision source cannot attribute the hit to a specific entity (e.g. a
/// heightfield or an unowned static collider).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleCollisionEvent {
    /// World-space contact point.
    pub position: Vec3,
    /// World-space surface normal at the contact point.
    pub normal: Vec3,
    /// The entity the particle collided with, if known.
    pub collided: Option<Entity>,
}

impl Event for ParticleCollisionEvent {}

/// Per-emitter opt-in for particle events (stored on [`ParticleEffect`]).
///
/// All flags default to `false` so an effect that does not use events pays
/// nothing: the simulate step keeps the allocation-free kill path and never
/// queries a collision provider.
///
/// [`ParticleEffect`]: crate::effect::ParticleEffect
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EventConfig {
    /// Emit a [`ParticleDeathEvent`] for every particle that dies of old age.
    #[serde(default)]
    pub death: bool,
    /// Emit [`ParticleCollisionEvent`]s (requires a [`CollisionProvider`]).
    #[serde(default)]
    pub collision: bool,
    /// Physics layer mask used when testing collisions. Ignored unless
    /// [`collision`](Self::collision) is set.
    #[serde(default)]
    pub collision_layers: u32,
}

impl EventConfig {
    /// Whether any event is enabled (used to skip event bookkeeping entirely).
    #[inline]
    pub fn any(&self) -> bool {
        self.death || self.collision
    }
}

/// A source of per-particle collisions for the simulate step.
///
/// Implemented by a future physics-bridge unit; this crate only defines the
/// trait so the data path exists. A provider is handed a particle's previous
/// and current position (a swept segment) plus the configured layer mask and
/// returns a [`ParticleCollisionEvent`] when the segment hits a collider.
///
/// The default [`NoCollisions`] provider always returns `None`, so enabling
/// [`EventConfig::collision`] without supplying a real provider is inert (the
/// documented stub behavior).
pub trait CollisionProvider {
    /// Test the swept segment `prev -> curr` against the physics world.
    ///
    /// `layers` is the emitter's [`EventConfig::collision_layers`] mask. Returns
    /// `Some(event)` on the first hit along the segment, else `None`.
    fn raycast(&self, prev: Vec3, curr: Vec3, layers: u32) -> Option<ParticleCollisionEvent>;
}

/// The no-op [`CollisionProvider`]: never reports a collision.
///
/// Used as the default when collision events are enabled but no physics bridge
/// has supplied a real provider yet. Keeps the collision data path compiled and
/// testable without depending on `acacia-physics` from this crate.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoCollisions;

impl CollisionProvider for NoCollisions {
    #[inline]
    fn raycast(&self, _prev: Vec3, _curr: Vec3, _layers: u32) -> Option<ParticleCollisionEvent> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_config_default_is_all_off() {
        let cfg = EventConfig::default();
        assert!(!cfg.death);
        assert!(!cfg.collision);
        assert_eq!(cfg.collision_layers, 0);
        assert!(!cfg.any());
    }

    #[test]
    fn event_config_any_reports_enabled_events() {
        assert!(EventConfig {
            death: true,
            ..Default::default()
        }
        .any());
        assert!(EventConfig {
            collision: true,
            ..Default::default()
        }
        .any());
    }

    #[test]
    fn event_config_round_trips() {
        let cfg = EventConfig {
            death: true,
            collision: true,
            collision_layers: 0xFF,
        };
        let toml = toml::to_string(&cfg).expect("serialize");
        let parsed: EventConfig = toml::from_str(&toml).expect("deserialize");
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn no_collisions_provider_never_hits() {
        let provider = NoCollisions;
        assert_eq!(
            provider.raycast(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 0xFF),
            None
        );
    }

    #[test]
    fn death_event_holds_final_state() {
        let e = ParticleDeathEvent {
            position: Vec3::new(1.0, 2.0, 3.0),
            velocity: Vec3::new(0.0, -1.0, 0.0),
            lifetime: 2.5,
        };
        assert_eq!(e.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(e.lifetime, 2.5);
    }

    #[test]
    fn collision_event_optional_entity() {
        let hit = ParticleCollisionEvent {
            position: Vec3::ZERO,
            normal: Vec3::Y,
            collided: Some(Entity::new(7, 1)),
        };
        assert_eq!(hit.collided, Some(Entity::new(7, 1)));
        let miss_entity = ParticleCollisionEvent {
            position: Vec3::ZERO,
            normal: Vec3::Y,
            collided: None,
        };
        assert!(miss_entity.collided.is_none());
    }
}

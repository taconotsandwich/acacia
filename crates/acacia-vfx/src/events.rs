//! Particle lifecycle events and their opt-in configuration.
//!
//! Two events are defined, mirroring the particle spec §14:
//!
//! - [`ParticleDeathEvent`] — emitted when a particle reaches the end of its
//!   lifetime (`age >= lifetime`) and is removed. Carries the dying particle's
//!   last position, velocity, and (total) lifetime.
//! - [`ParticleCollisionEvent`] — emitted when a particle's swept segment hits a
//!   collider. Carries the contact position, surface normal, and the collided
//!   entity (if known).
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
//! [`ParticleSystem3D::take_death_events`](crate::emitter::ParticleSystem3D::take_death_events)
//! and
//! [`ParticleSystem3D::take_collision_events`](crate::emitter::ParticleSystem3D::take_collision_events)).
//! The ECS systems ([`particle_simulate_3d`](crate::simulate::particle_simulate_3d) /
//! [`particle_simulate_2d`](crate::simulate::particle_simulate_2d)) then forward
//! those buffers into event writers, so both the in-place buffers and the engine
//! event bus see the same events.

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
/// ([`response`](Self::response)). Either alone runs the query, both together
/// run it once. The layer mask therefore belongs here, with the query it
/// filters, rather than beside the event opt-in.
///
/// [`ParticleEffect`]: crate::effect::ParticleEffect
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CollisionConfig {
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
        assert!(!cfg.any());
    }

    #[test]
    fn collision_config_default_is_response_off_on_every_layer() {
        let cfg = CollisionConfig::default();
        assert!(!cfg.response);
        assert_eq!(cfg.bounce, 1.0);
        assert_eq!(cfg.dampen, 0.0);
        assert_eq!(cfg.lifetime_loss, 0.0);
        // A zero mask would match no collider, so an effect that enables
        // collisions without naming layers must still hit the world.
        assert_eq!(cfg.layers, u32::MAX);
    }

    #[test]
    fn collision_config_round_trips() {
        let cfg = CollisionConfig {
            response: true,
            bounce: 0.25,
            dampen: 0.5,
            lifetime_loss: 0.75,
            layers: 0xF0F0,
        };
        let toml = toml::to_string(&cfg).expect("serialize");
        let parsed: CollisionConfig = toml::from_str(&toml).expect("deserialize");
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn collision_config_fills_defaults_for_omitted_fields() {
        // An authored block that names only the gate keeps every other knob at
        // its default (notably the all-layers mask).
        let parsed: CollisionConfig = toml::from_str("response = true").expect("deserialize");
        assert_eq!(
            parsed,
            CollisionConfig {
                response: true,
                ..Default::default()
            }
        );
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

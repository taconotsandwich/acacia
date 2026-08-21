//! Sub-emitters: child effects released at a parent particle's events.
//!
//! An effect authors its children in [`ParticleEffect::sub_emitters`]: each
//! [`SubEmitterDesc`](crate::effect::SubEmitterDesc) names the parent-particle
//! event that fires it, the child effect to release, and how many child
//! particles one firing releases.
//!
//! ## Runtime state, never authored state
//!
//! Firing a sub-emitter creates *runtime* particle state only. The child effect
//! asset is read, never written: the released particles land in a
//! [`SubEmitterState`] buffer owned by the parent emitter component, alongside
//! the parent's own [`ParticleBuffer`]. Nothing here mutates an authored
//! document.
//!
//! ## One level, by construction
//!
//! A [`SubEmitterState`] holds particles but no children of its own, so a chain
//! can never recurse: if a child effect authors `sub_emitters`, those are not
//! released, and [`SubEmitterState::report_nested_chain`] warns once per parent
//! emitter so the drop is visible rather than silent. This is the
//! [`SUB_EMITTER_CHAIN_LIMIT`].
//!
//! ## Spawn basis
//!
//! A firing spawns at the parent particle's world position, with the parent
//! particle's velocity handed to the child as its emitter velocity (so a child
//! authoring an `InheritVelocity::Initial` modifier carries the parent's
//! motion) and with the child's local shape directions rotated so local `+Y`
//! points along that velocity — the same axis a `Cone` shape opens along. A
//! collision firing uses the contact normal as that direction, so debris sprays
//! off the surface.
//!
//! Child emission is trigger-driven only: a child's own `spawn_rate` and
//! `bursts` are not run (its emitter is a transient particle, not a placed
//! node), and a child with a `MeshSurface` shape falls back to point emission
//! because no mesh sampling data is resolved for a child.

use acacia_core::AssetRef;
use glam::{Quat, Vec2, Vec3};

use crate::buffer::{ParticleBuffer, ParticleVec};
use crate::curve::Lerp;
use crate::effect::{ParticleEffect, SubEmitterDesc};
use crate::events::{ParticleCollisionEvent, ParticleDeathEvent};
use crate::kill::kill_expired;
use crate::modifier::{Modifier, ModifierContext};

/// How many levels of sub-emitter a released child may itself release.
///
/// One: a parent's children are simulated, a child's own authored
/// `sub_emitters` are not. See the module docs.
pub const SUB_EMITTER_CHAIN_LIMIT: u32 = 1;

/// Particle events that release a child (sub-)emitter.
///
/// The runtime mirror of
/// [`SubEmitterEventDesc`](crate::effect::SubEmitterEventDesc), which is what an
/// effect document authors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubEmitterEvent {
    /// Fired when a parent particle is born.
    Birth,
    /// Fired when a parent particle dies (age reaches its lifetime).
    Death,
    /// Fired when a parent particle collides with the world.
    Collision,
}

/// Which parent-particle events an effect's authored sub-emitters need
/// captured this step.
///
/// All-false for the overwhelmingly common effect that authors no sub-emitters,
/// which is what keeps the capture buffers off the hot path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AuthoredEvents {
    /// At least one sub-emitter fires on [`SubEmitterEvent::Birth`].
    pub birth: bool,
    /// At least one sub-emitter fires on [`SubEmitterEvent::Death`].
    pub death: bool,
    /// At least one sub-emitter fires on [`SubEmitterEvent::Collision`].
    pub collision: bool,
}

/// Which events the authored `descs` fire on.
pub fn authored_events(descs: &[SubEmitterDesc]) -> AuthoredEvents {
    let mut fires = AuthoredEvents::default();
    for desc in descs {
        match SubEmitterEvent::from(desc.event) {
            SubEmitterEvent::Birth => fires.birth = true,
            SubEmitterEvent::Death => fires.death = true,
            SubEmitterEvent::Collision => fires.collision = true,
        }
    }
    fires
}

/// Where one firing of a sub-emitter releases its particles.
///
/// `velocity` doubles as the spawn basis direction: the child's local `+Y` is
/// rotated onto it (see the module docs). For a collision firing it is the
/// contact normal, not the parent particle's velocity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TriggerPoint<V> {
    /// World-space position of the parent particle at the event.
    pub position: V,
    /// World-space direction the child is oriented along and inherits.
    pub velocity: V,
}

/// The parent-particle events captured during one simulate step, in the form
/// the sub-emitter release loop reads them.
///
/// Deaths and collisions reuse the engine's existing event structs (both store
/// [`Vec3`]); they are projected back onto the emitter's own vector type with
/// [`ParticleVec::from_vec3`], which round-trips exactly for both dimensions.
pub struct TriggerSources<'a, V: ParticleVec> {
    /// Parent particles spawned this step.
    pub births: &'a [TriggerPoint<V>],
    /// Parent particles that expired this step.
    pub deaths: &'a [ParticleDeathEvent],
    /// Parent particle collisions recorded this step.
    pub collisions: &'a [ParticleCollisionEvent],
}

impl<V: ParticleVec> TriggerSources<'_, V> {
    /// How many times `event` fired this step.
    pub fn len(&self, event: SubEmitterEvent) -> usize {
        match event {
            SubEmitterEvent::Birth => self.births.len(),
            SubEmitterEvent::Death => self.deaths.len(),
            SubEmitterEvent::Collision => self.collisions.len(),
        }
    }

    /// Whether `event` did not fire at all this step.
    pub fn is_empty(&self, event: SubEmitterEvent) -> bool {
        self.len(event) == 0
    }

    /// The `index`-th firing of `event`, or `None` past the end.
    pub fn get(&self, event: SubEmitterEvent, index: usize) -> Option<TriggerPoint<V>> {
        match event {
            SubEmitterEvent::Birth => self.births.get(index).copied(),
            SubEmitterEvent::Death => self.deaths.get(index).map(|death| TriggerPoint {
                position: V::from_vec3(death.position),
                velocity: V::from_vec3(death.velocity),
            }),
            SubEmitterEvent::Collision => {
                self.collisions.get(index).map(|hit| TriggerPoint {
                    position: V::from_vec3(hit.position),
                    // Debris sprays along the surface normal, not along the
                    // incoming particle's velocity.
                    velocity: V::from_vec3(hit.normal),
                })
            }
        }
    }
}

/// The live particles one authored sub-emitter has released, plus the
/// bookkeeping needed to keep simulating them.
///
/// Owned by the parent emitter component (runtime-only, never serialized) and
/// kept one-to-one with the parent effect's authored `sub_emitters` by
/// [`sync_states`].
#[derive(Debug, Clone)]
pub struct SubEmitterState<V: ParticleVec> {
    effect: AssetRef<ParticleEffect>,
    event: SubEmitterEvent,
    particles: ParticleBuffer<V>,
    elapsed: f32,
    nested_reported: bool,
}

impl<V: ParticleVec> SubEmitterState<V> {
    /// An empty state for one authored sub-emitter entry.
    pub fn new(effect: AssetRef<ParticleEffect>, event: SubEmitterEvent) -> Self {
        Self {
            effect,
            event,
            particles: ParticleBuffer::default(),
            elapsed: 0.0,
            nested_reported: false,
        }
    }

    /// The child effect this sub-emitter releases.
    pub fn effect(&self) -> AssetRef<ParticleEffect> {
        self.effect
    }

    /// The parent-particle event that fires this sub-emitter.
    pub fn event(&self) -> SubEmitterEvent {
        self.event
    }

    /// The child particles currently alive.
    pub fn particles(&self) -> &ParticleBuffer<V> {
        &self.particles
    }

    /// Mutable access to the child particles (for the release step).
    pub fn particles_mut(&mut self) -> &mut ParticleBuffer<V> {
        &mut self.particles
    }

    /// Seconds of simulation this sub-emitter's particles have seen.
    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    /// Drop every released child particle and reset the child timeline.
    pub fn clear(&mut self) {
        self.particles.clear();
        self.elapsed = 0.0;
    }

    /// Warn once when `child` authors sub-emitters of its own, which this
    /// one-level chain does not release.
    pub fn report_nested_chain(&mut self, child: &ParticleEffect) {
        if self.nested_reported || child.sub_emitters.is_empty() {
            return;
        }
        self.nested_reported = true;
        tracing::warn!(
            effect = %self.effect.id(),
            nested = child.sub_emitters.len(),
            limit = SUB_EMITTER_CHAIN_LIMIT,
            "particle sub-emitter chains stop after one level: this child effect's own sub_emitters are never released"
        );
    }
}

/// Keep `states` one-to-one with the authored `descs`.
///
/// Rebuilds from scratch (dropping any live child particles) whenever the
/// authored list no longer matches — a different length, a re-pointed child
/// effect, or a different event. That only happens when the parent effect asset
/// itself is replaced, so the common path is a cheap all-equal scan.
pub fn sync_states<V: ParticleVec>(states: &mut Vec<SubEmitterState<V>>, descs: &[SubEmitterDesc]) {
    let matches = states.len() == descs.len()
        && states
            .iter()
            .zip(descs)
            .all(|(state, desc)| state.effect == desc.effect && state.event == desc.event.into());
    if matches {
        return;
    }
    states.clear();
    states.extend(
        descs
            .iter()
            .map(|desc| SubEmitterState::new(desc.effect, desc.event.into())),
    );
}

/// Age, modify, integrate, and kill one sub-emitter's released particles.
///
/// The child analogue of steps 5-8 of
/// [`simulate_emitter`](crate::simulate::simulate_emitter), with the same delta
/// sanitization. A child has no emitter transform of its own — its emitter was a
/// parent particle that has usually already died — so the modifier context
/// carries a zero emitter position and velocity, which makes a child's
/// per-frame `InheritVelocity::Current` a no-op. Collision and death events are
/// not captured for children: those feed sub-emitter releases, and the chain
/// stops here.
pub fn advance_sub_particles<V: ParticleVec + Lerp>(
    state: &mut SubEmitterState<V>,
    modifiers: &[Modifier<V>],
    dt: f32,
) {
    let dt = if dt.is_finite() {
        dt.clamp(0.0, crate::simulate::MAX_DELTA_SECS)
    } else {
        0.0
    };
    if dt <= 0.0 || state.particles.is_empty() {
        return;
    }
    state.elapsed += dt;
    for age in state.particles.ages_mut() {
        *age += dt;
    }
    let ctx = ModifierContext {
        delta_time: dt,
        elapsed: state.elapsed,
        emitter_position: V::zero(),
        emitter_velocity: V::zero(),
    };
    for modifier in modifiers {
        modifier.apply(&mut state.particles, &ctx);
    }
    let count = state.particles.count() as usize;
    for i in 0..count {
        let velocity = state.particles.velocities()[i];
        state.particles.positions_mut()[i] = state.particles.positions()[i] + velocity * dt;
    }
    kill_expired(&mut state.particles);
}

/// Rotate a child's local-space vectors so local `+Y` points along `dir` (3D).
///
/// A degenerate (zero or non-finite) direction yields the identity rotation, so
/// a child released at a motionless parent particle keeps the effect's authored
/// orientation instead of picking up a NaN basis.
pub fn rotate_from_dir_3d(dir: Vec3) -> impl Fn(Vec3) -> Vec3 {
    let rotation = if dir.is_finite() && dir.length_squared() > 1.0e-12 {
        Quat::from_rotation_arc(Vec3::Y, dir.normalize())
    } else {
        Quat::IDENTITY
    };
    move |v| rotation * v
}

/// Rotate a child's local-space vectors so local `+Y` points along `dir` (2D).
///
/// The 2D analogue of [`rotate_from_dir_3d`], with the same degenerate-direction
/// fallback to no rotation.
pub fn rotate_from_dir_2d(dir: Vec2) -> impl Fn(Vec2) -> Vec2 {
    let (sin, cos) = if dir.is_finite() && dir.length_squared() > 1.0e-12 {
        // Angle carrying +Y onto `dir`.
        (dir.y.atan2(dir.x) - std::f32::consts::FRAC_PI_2).sin_cos()
    } else {
        (0.0, 1.0)
    };
    move |v: Vec2| Vec2::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
}

#[cfg(test)]
#[path = "tests/sub_emitter/mod.rs"]
mod tests;

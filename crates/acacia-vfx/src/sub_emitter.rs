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
//! Child emission is trigger-driven only: a child's own emission rates and
//! bursts are not run (its emitter is a transient particle, not a placed
//! node), and a child with a `MeshSurface` shape falls back to point emission
//! because no mesh sampling data is resolved for a child. Released particles
//! simulate in world space and evaluate their start values at cycle progress
//! zero.

use acacia_core::AssetRef;

use crate::buffer::{MAX_PARTICLE_CAPACITY, ParticleBuffer, ParticleVec};
use crate::compiled::{CompiledEffect, EvalContext};
use crate::effect::{ParticleEffect, SubEmitterDesc, SubEmitterEventDesc};
use crate::emitter::StepScratch;
use crate::events::kit::{ParticleEventRecords, ParticleEvents};
use crate::random::{ParticleRandom, channel, hash_u32, particle_seed};
use crate::simulate::{
    OpContext, finite, initial_values, integrate, kill_expired_in, run_ops, sanitize_dt,
};
use crate::space::{EmitterTransform, SimFrame, SimVec};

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

impl From<SubEmitterEventDesc> for SubEmitterEvent {
    fn from(event: SubEmitterEventDesc) -> Self {
        match event {
            SubEmitterEventDesc::Birth => Self::Birth,
            SubEmitterEventDesc::Death => Self::Death,
            SubEmitterEventDesc::Collision => Self::Collision,
        }
    }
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
    /// The parent particle's random seed, which keys its children's seeds.
    pub seed: u32,
}

/// The parent-particle events captured during one simulate step, in the form
/// the sub-emitter release loop reads them.
///
/// Deaths and collisions reuse the engine's existing event structs (both store
/// [`Vec3`]); they are projected back onto the emitter's own vector type with
/// [`ParticleVec::from_vec3`], which round-trips exactly for both dimensions.
pub struct TriggerSources<'a, V: ParticleVec, E: ParticleEvents = ParticleEventRecords> {
    /// Parent particles spawned this step.
    pub births: &'a [TriggerPoint<V>],
    /// Parent particles that expired this step.
    pub deaths: &'a [E::Death],
    /// The seed of each parent particle in `deaths`.
    pub death_seeds: &'a [u32],
    /// Parent particle collisions recorded this step.
    pub collisions: &'a [E::Collision],
    /// The seed of each colliding parent particle in `collisions`.
    pub collision_seeds: &'a [u32],
}

impl<V: ParticleVec, E: ParticleEvents> TriggerSources<'_, V, E> {
    /// How many times `event` fired this step.
    pub fn len(&self, event: SubEmitterEvent) -> usize {
        match event {
            SubEmitterEvent::Birth => self.births.len(),
            SubEmitterEvent::Death => self.deaths.len(),
            SubEmitterEvent::Collision => self.collisions.len(),
        }
    }

    /// Whether `event` did not fire at all this step.
    #[cfg(test)]
    pub fn is_empty(&self, event: SubEmitterEvent) -> bool {
        self.len(event) == 0
    }

    /// The `index`-th firing of `event`, or `None` past the end.
    pub fn get(&self, event: SubEmitterEvent, index: usize) -> Option<TriggerPoint<V>> {
        match event {
            SubEmitterEvent::Birth => self.births.get(index).copied(),
            SubEmitterEvent::Death => self.deaths.get(index).map(|death| TriggerPoint {
                position: V::from_vec3(E::death_vectors(death).0),
                velocity: V::from_vec3(E::death_vectors(death).1),
                seed: self.death_seeds.get(index).copied().unwrap_or(0),
            }),
            SubEmitterEvent::Collision => {
                self.collisions.get(index).map(|hit| TriggerPoint {
                    position: V::from_vec3(E::collision_vectors(hit).0),
                    // Debris sprays along the surface normal, not along the
                    // incoming particle's velocity.
                    velocity: V::from_vec3(E::collision_vectors(hit).1),
                    seed: self.collision_seeds.get(index).copied().unwrap_or(0),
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
    /// Seconds simulated since the GPU backend's trail history last shifted
    /// (the CPU keeps its own in the particle buffer).
    pub(crate) gpu_trail_clock: f32,
    nested_reported: bool,
    scratch: StepScratch<V>,
}

impl<V: ParticleVec> SubEmitterState<V> {
    /// An empty state for one authored sub-emitter entry.
    pub fn new(effect: AssetRef<ParticleEffect>, event: SubEmitterEvent) -> Self {
        Self {
            effect,
            event,
            particles: ParticleBuffer::default(),
            elapsed: 0.0,
            gpu_trail_clock: 0.0,
            nested_reported: false,
            scratch: StepScratch::default(),
        }
    }

    /// The child effect this sub-emitter releases.
    pub fn effect(&self) -> AssetRef<ParticleEffect> {
        self.effect
    }

    /// The parent-particle event that fires this sub-emitter.
    #[cfg(test)]
    pub fn event(&self) -> SubEmitterEvent {
        self.event
    }

    /// The child particles currently alive.
    pub fn particles(&self) -> &ParticleBuffer<V> {
        &self.particles
    }

    /// Mutable access to the child particles (for the release step).
    #[cfg(test)]
    pub fn particles_mut(&mut self) -> &mut ParticleBuffer<V> {
        &mut self.particles
    }

    /// Seconds this sub-emitter has run (it scrolls the children's noise).
    #[cfg(test)]
    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    /// Advance the sub-emitter's clock by `dt`; returns the new time. Both
    /// backends advance it every step the parent runs, alive children or not.
    pub(crate) fn tick(&mut self, dt: f32) -> f32 {
        self.elapsed += dt;
        self.elapsed
    }

    /// Drop every released child particle and reset the child timeline.
    pub fn clear(&mut self) {
        self.particles.clear();
        self.elapsed = 0.0;
        self.gpu_trail_clock = 0.0;
    }

    /// Warn once when `child` authors sub-emitters of its own, which this
    /// one-level chain does not release.
    pub(crate) fn report_nested_chain(&mut self, child: &CompiledEffect) {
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

/// The seed sub-emitter entry `index` of an emitter seeded `seed` releases
/// its children with.
pub(crate) fn sub_emitter_seed(seed: u32, index: usize) -> u32 {
    hash_u32(seed ^ channel::SUB_EMITTER.wrapping_add(index as u32))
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

/// Release `count` particles of `child` at every firing of `state`'s event.
///
/// `seed` is the parent emitter's 32-bit seed and `index` the entry's place
/// in the parent effect's `sub_emitters`; with the parent particle's seed and
/// the child's place in its firing they key each child particle's seed, so a
/// child's values do not depend on the order the events were recorded in
/// (the GPU backend records them in no particular order).
pub(crate) fn release<V: SimVec, E: ParticleEvents>(
    state: &mut SubEmitterState<V>,
    child: &CompiledEffect,
    count: u32,
    sources: &TriggerSources<'_, V, E>,
    seed: u32,
    index: usize,
    budget: Option<&mut crate::budget::VfxBudget>,
) {
    let firings = sources.len(state.event);
    if firings == 0 || count == 0 {
        return;
    }
    // Sized lazily, only while empty, so no live child is ever discarded.
    let cap = child.lifecycle.max_particles.min(MAX_PARTICLE_CAPACITY);
    if state.particles.is_empty() && state.particles.capacity() < cap {
        state.particles = ParticleBuffer::with_capacity(cap);
    }
    state.particles.apply_layout(&child.layout);
    let room = cap
        .min(state.particles.capacity())
        .saturating_sub(state.particles.count());
    let wanted = (firings as u32).saturating_mul(count).min(room);
    let mut remaining = budget.map_or(wanted, |budget| budget.reserve(wanted));
    let seed = sub_emitter_seed(seed, index);
    let eval = EvalContext {
        luts: &child.luts,
        parameters: &child.default_parameters,
    };
    for firing in 0..firings {
        let Some(point) = sources.get(state.event, firing) else {
            break;
        };
        let transform = EmitterTransform::new(point.position, V::rotation_from_dir(point.velocity));
        let first = hash_u32(point.seed);
        for particle in 0..count {
            if remaining == 0 {
                return;
            }
            remaining -= 1;
            let random = ParticleRandom::new(particle_seed(seed, first.wrapping_add(particle)));
            let (position, direction) = child.shape.sample::<V>(random, None);
            let speed = child.initial.speed.eval(0.0, random, channel::SPEED, eval);
            let mut inherit = 0.0;
            for (factor, channel) in &child.ops.inherit_initial {
                inherit += factor.eval(0.0, random, *channel, eval);
            }
            let mut init = initial_values::<V>(child, random, 0.0, eval);
            init.position = transform.point_to_world(position);
            init.velocity = transform.vector_to_world(direction) * finite(speed)
                + point.velocity * finite(inherit);
            if state.particles.push_particle(init).is_none() {
                return;
            }
        }
    }
}

/// Age, run the child's ops on, move and retire one sub-emitter's released
/// particles, in world space.
///
/// A child has no emitter of its own (its emitter was a parent particle that
/// has usually already died), so per-step `InheritVelocity` inherits nothing.
/// Collision and death events are not captured for children: they would
/// only feed further releases, and the chain stops here.
pub(crate) fn advance<V: SimVec>(state: &mut SubEmitterState<V>, child: &CompiledEffect, dt: f32) {
    let dt = sanitize_dt(dt);
    if dt <= 0.0 {
        return;
    }
    state.tick(dt);
    if state.particles.is_empty() {
        return;
    }
    for age in state.particles.ages_mut() {
        *age += dt;
    }
    let cx = OpContext {
        dt,
        time: state.elapsed,
        frame: SimFrame {
            transform: EmitterTransform::default(),
            local: false,
        },
        emitter_velocity: V::zero(),
        eval: EvalContext {
            luts: &child.luts,
            parameters: &child.default_parameters,
        },
    };
    run_ops(&mut state.particles, child, &cx, &mut state.scratch);
    integrate::<V, ParticleEventRecords>(
        &mut state.particles,
        &state.scratch.offset,
        &cx,
        None,
        None,
    );
    if child.layout.trail {
        state.particles.enable_trail();
        state.particles.record_trail(dt, child.trail_interval);
    }
    kill_expired_in::<V, ParticleEventRecords>(&mut state.particles, cx.frame, None);
}

#[cfg(test)]
#[path = "tests/sub_emitter/mod.rs"]
mod tests;

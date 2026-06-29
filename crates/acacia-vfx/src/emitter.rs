//! Particle emitter ECS components and their playback state machine.
//!
//! Particles are not individual ECS entities. Each emitter component owns a
//! contiguous [`ParticleBuffer<V>`] of its live particles (SoA layout). There
//! are two concrete, dimension-specific components — [`ParticleEmitter`] (3D,
//! `Vec3`) and [`ParticleEmitter2D`] (2D, `Vec2`) — so the public component API
//! stays free of runtime generics (NativeAOT-safe, per the engine conventions).
//!
//! ## Serialization
//!
//! The components derive `serde` so they can appear in node files. The authored
//! fields (`effect`, `backend`, `seed`, `max_particles`, `auto_play`) round-trip
//! to disk; the live simulation state (`particles`, `accumulator`, `elapsed`,
//! `state`) is marked `#[serde(skip)]` and rebuilt at runtime.
//!
//! The effect reference is stored as a serializable [`AssetRef<ParticleEffect>`]
//! (a typed `AssetId` wrapper), *not* a [`Handle<ParticleEffect>`]: handles are
//! runtime-only and not `serde`-friendly, matching how `acacia-render` /
//! `acacia-render2d` store asset references in their serde components. The
//! ergonomic [`new`](ParticleEmitter::new) constructor still accepts a
//! `Handle<ParticleEffect>` and records its id; the asset system resolves the
//! id back into a live handle when simulation needs the effect data.

use acacia_core::{AssetRef, Resource};
use acacia_loader::Handle;
#[cfg(feature = "particles2d")]
use glam::Vec2;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::buffer::ParticleBuffer;
use crate::effect::ParticleEffect;

// ---------------------------------------------------------------------------
// EmitterState / ParticleBackend
// ---------------------------------------------------------------------------

/// Playback state of an emitter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EmitterState {
    /// Simulating and emitting (the default for a freshly spawned emitter).
    #[default]
    Playing,
    /// Frozen: no simulation and no emission, but particles are retained.
    Paused,
    /// Stopped: no simulation and no rendering. Particles are cleared.
    Stopped,
}

impl EmitterState {
    /// The initial playback state implied by an emitter's `auto_play` field.
    ///
    /// `auto_play = true` begins [`Playing`](EmitterState::Playing) (the
    /// default); `auto_play = false` begins [`Stopped`](EmitterState::Stopped)
    /// so the emitter sits idle and emits nothing until `Play()` (or
    /// `restart()`) is called. Centralizing this mapping keeps every emitter
    /// construction path (Default, `from_ref`, FFI `into`, deserialized node
    /// data) from silently ignoring `auto_play`.
    pub const fn from_auto_play(auto_play: bool) -> Self {
        if auto_play {
            EmitterState::Playing
        } else {
            EmitterState::Stopped
        }
    }
}

/// Which simulation backend an emitter uses.
///
/// Set per-emitter so the same [`ParticleEffect`] asset can drive either path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ParticleBackend {
    /// Modifiers run in Rust on the CPU; the instance buffer is uploaded each
    /// frame.
    #[default]
    Cpu,
    /// Spawn parameters are uploaded and compute passes are dispatched on the
    /// GPU.
    Gpu,
}

// ---------------------------------------------------------------------------
// Emitter component definitions
// ---------------------------------------------------------------------------

/// Generate a concrete, dimension-specific emitter component.
///
/// The 3D and 2D emitters are identical apart from the particle vector type, so
/// a macro keeps them in lockstep while still producing concrete (non-generic)
/// component types.
macro_rules! define_emitter {
    (
        $(#[$meta:meta])*
        $name:ident, $vec:ty, $doc_dim:literal,
        shadow = $shadow:ident = $shadow_str:literal,
        shape_method = $shape_method:ident,
        modifiers_method = $modifiers_method:ident,
        sampler = $sampler:path
    ) => {
        /// Authored (serde-visible) fields of the emitter, used purely as the
        /// `#[serde(from)]` source so deserialization runs through the same
        /// `auto_play` -> [`EmitterState`] initialization as every other
        /// constructor (the runtime `state` field is `#[serde(skip)]`, so a
        /// derived `Deserialize` would otherwise always reset it to `Playing`
        /// and ignore a deserialized `auto_play = false`).
        #[derive(serde::Deserialize)]
        struct $shadow {
            effect: AssetRef<ParticleEffect>,
            #[serde(default)]
            backend: ParticleBackend,
            #[serde(default)]
            seed: u64,
            #[serde(default)]
            max_particles: u32,
            #[serde(default = "default_true")]
            auto_play: bool,
        }

        impl From<$shadow> for $name {
            fn from(shadow: $shadow) -> Self {
                Self::from_authored(
                    shadow.effect,
                    shadow.backend,
                    shadow.seed,
                    shadow.max_particles,
                    shadow.auto_play,
                )
            }
        }

        $(#[$meta])*
        #[doc = concat!("A ", $doc_dim, " particle emitter component.")]
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize, acacia_ecs::Component)]
        // Deserialize routes through the authored-fields shadow so `auto_play`
        // initializes `state` (see `$shadow`). Serialize stays derived (it skips
        // the runtime fields), so the on-disk format is unchanged.
        #[serde(from = $shadow_str)]
        pub struct $name {
            /// Reference to the effect asset describing this emitter's behavior.
            ///
            /// Serializable id wrapper; resolve into a live
            /// [`Handle<ParticleEffect>`] via the asset system before reading
            /// effect data.
            pub effect: AssetRef<ParticleEffect>,
            /// CPU vs GPU simulation backend for this emitter.
            #[serde(default)]
            pub backend: ParticleBackend,
            /// Deterministic RNG seed; a given seed replays identically.
            #[serde(default)]
            pub seed: u64,
            /// Per-emitter cap on simultaneously live particles.
            #[serde(default)]
            pub max_particles: u32,
            /// Whether the emitter begins [`EmitterState::Playing`] on spawn.
            #[serde(default = "default_true")]
            pub auto_play: bool,

            /// Live particle storage (runtime-only).
            #[serde(skip)]
            particles: ParticleBuffer<$vec>,
            /// Fractional spawn accumulator (runtime-only).
            #[serde(skip)]
            accumulator: f32,
            /// Seconds the emitter has been playing (runtime-only).
            #[serde(skip)]
            elapsed: f32,
            /// Current playback state (runtime-only).
            #[serde(skip)]
            state: EmitterState,
            /// Particles queued by [`emit`](Self::emit) for the next simulate
            /// step to spawn (runtime-only). Drained to zero each step.
            #[serde(skip)]
            pending_emit: u32,
            /// Emitter world position recorded at the end of the previous
            /// simulate step (runtime-only). Used to derive the per-frame
            /// emitter velocity (`(pos - last_pos) / dt`) that drives
            /// inherited-velocity modifiers. `None` until the first step.
            #[serde(skip)]
            last_world_pos: Option<$vec>,
            /// Death events captured during the most recent simulate step
            /// (runtime-only). Populated only when the effect enables death
            /// events; drained by [`take_death_events`](Self::take_death_events)
            /// (the ECS system forwards them to an `EventWriter`).
            #[serde(skip)]
            death_events: Vec<crate::events::ParticleDeathEvent>,
            /// Collision events captured during the most recent simulate step
            /// (runtime-only). Populated only when the effect enables collision
            /// events and the simulate system has a collision provider; drained
            /// by [`take_collision_events`](Self::take_collision_events).
            #[serde(skip)]
            collision_events: Vec<crate::events::ParticleCollisionEvent>,
        }

        impl Default for $name {
            fn default() -> Self {
                Self::from_authored(
                    AssetRef::nil(),
                    ParticleBackend::Cpu,
                    0,
                    1000,
                    true,
                )
            }
        }

        impl $name {
            /// Build an emitter from its authored fields, deriving the initial
            /// playback [`state`](EmitterState) from `auto_play`
            /// (`true` -> [`Playing`](EmitterState::Playing),
            /// `false` -> [`Stopped`](EmitterState::Stopped)).
            ///
            /// This is the single construction chokepoint: `Default`, the serde
            /// `#[serde(from)]` path, and the FFI `into` conversion all funnel
            /// through here so `auto_play` can never be silently ignored. The
            /// runtime fields (particles, accumulator, elapsed, pending emit,
            /// death events) start empty.
            pub fn from_authored(
                effect: AssetRef<ParticleEffect>,
                backend: ParticleBackend,
                seed: u64,
                max_particles: u32,
                auto_play: bool,
            ) -> Self {
                Self {
                    effect,
                    backend,
                    seed,
                    max_particles,
                    auto_play,
                    particles: ParticleBuffer::default(),
                    accumulator: 0.0,
                    elapsed: 0.0,
                    state: EmitterState::from_auto_play(auto_play),
                    pending_emit: 0,
                    last_world_pos: None,
                    death_events: Vec::new(),
                    collision_events: Vec::new(),
                }
            }

            /// Create an emitter referencing `effect`.
            ///
            /// The handle's [`AssetId`](acacia_core::AssetId) is recorded as the
            /// effect reference; the handle itself is not stored (it is
            /// runtime-only and re-resolved by the asset system). Other fields
            /// take their [`Default`] values.
            pub fn new(effect: Handle<ParticleEffect>) -> Self {
                Self {
                    effect: AssetRef::new(effect.id()),
                    ..Default::default()
                }
            }

            /// Create an emitter from a serializable [`AssetRef`] reference.
            pub fn from_ref(effect: AssetRef<ParticleEffect>) -> Self {
                Self {
                    effect,
                    ..Default::default()
                }
            }

            /// Transition to [`EmitterState::Playing`].
            pub fn play(&mut self) {
                self.state = EmitterState::Playing;
            }

            /// Transition to [`EmitterState::Paused`], retaining live particles.
            pub fn pause(&mut self) {
                self.state = EmitterState::Paused;
            }

            /// Transition to [`EmitterState::Stopped`] and clear all particles.
            pub fn stop(&mut self) {
                self.state = EmitterState::Stopped;
                self.clear();
            }

            /// Clear particles, reset playback time, and start playing again.
            pub fn restart(&mut self) {
                self.clear();
                self.elapsed = 0.0;
                self.state = EmitterState::Playing;
            }

            /// Whether the emitter is currently playing.
            pub fn is_playing(&self) -> bool {
                self.state == EmitterState::Playing
            }

            /// Whether the emitter is currently paused.
            pub fn is_paused(&self) -> bool {
                self.state == EmitterState::Paused
            }

            /// The current playback state.
            pub fn state(&self) -> EmitterState {
                self.state
            }

            /// Number of live particles.
            pub fn particle_count(&self) -> u32 {
                self.particles.count()
            }

            /// Read-only access to the particle buffer.
            pub fn particles(&self) -> &ParticleBuffer<$vec> {
                &self.particles
            }

            /// Mutable access to the particle buffer (for the simulate unit).
            pub fn particles_mut(&mut self) -> &mut ParticleBuffer<$vec> {
                &mut self.particles
            }

            /// Clear all live particles and reset the spawn accumulator.
            pub fn clear(&mut self) {
                self.particles.clear();
                self.accumulator = 0.0;
                self.pending_emit = 0;
            }

            /// Queue `count` particles to be spawned on the next simulate step.
            ///
            /// This is the script-facing entry point (`emitter.Emit(n)`): the
            /// count is accumulated into a pending counter that the
            /// `ParticleSimulate` system drains, so emission uses the same shape
            /// sampling, speed/lifetime ranges, and seeded RNG as the continuous
            /// spawn rate. Queuing is skipped while [`EmitterState::Stopped`].
            ///
            /// Repeated calls in one frame add up. Nothing spawns here directly
            /// — the next simulate step does the work (and respects
            /// [`max_particles`](Self::max_particles)).
            pub fn emit(&mut self, count: u32) {
                if self.state == EmitterState::Stopped {
                    return;
                }
                self.pending_emit = self.pending_emit.saturating_add(count);
            }

            /// Number of particles queued by [`emit`](Self::emit) and not yet
            /// drained by a simulate step.
            pub fn pending_emit(&self) -> u32 {
                self.pending_emit
            }

            /// Seconds the emitter has been playing.
            pub fn elapsed(&self) -> f32 {
                self.elapsed
            }

            /// The fractional spawn accumulator carried between steps.
            pub fn accumulator(&self) -> f32 {
                self.accumulator
            }

            /// Advance this emitter's simulation by `dt`.
            ///
            /// Builds the dimension-specific shape sampler and runtime modifier
            /// list from `effect`, then forwards every runtime field to
            /// [`simulate_emitter`](crate::simulate::simulate_emitter). `rotate`
            /// maps a local-space vector into world space (it receives the
            /// emitter's world rotation from the ECS system; tests pass
            /// identity). `world_pos` is the emitter's world-space position this
            /// frame.
            ///
            /// This is the simple entry point: no camera distance (full LOD),
            /// always visible, and no global budget. Use
            /// [`simulate_step_with`](Self::simulate_step_with) to supply LOD
            /// distance, frustum visibility, and a shared
            /// [`VfxBudget`](crate::budget::VfxBudget).
            ///
            /// No-op unless the emitter is [`Playing`](EmitterState::Playing) on
            /// the [`Cpu`](ParticleBackend::Cpu) backend (the GPU path is a
            /// later unit).
            pub fn simulate_step<R>(
                &mut self,
                effect: &ParticleEffect,
                dt: f32,
                world_pos: $vec,
                rotate: R,
            )
            where
                R: Fn($vec) -> $vec,
            {
                self.simulate_step_with(effect, dt, world_pos, rotate, None, true, None, None);
            }

            /// Advance this emitter's simulation by `dt`, with LOD distance,
            /// frustum visibility, and an optional shared particle budget.
            ///
            /// - `distance`: camera-to-emitter distance for distance LOD
            ///   (`None` = full LOD).
            /// - `visible`: whether the emitter is in the view frustum; combined
            ///   with the effect's culling config to decide off-screen
            ///   simulation.
            /// - `budget`: the frame-scoped [`VfxBudget`](crate::budget::VfxBudget)
            ///   shared across emitters; spawns are clamped to its remaining
            ///   headroom (existing particles are never killed).
            ///
            /// Death events (when the effect enables them) are captured into the
            /// emitter's internal buffer; drain them with
            /// [`take_death_events`](Self::take_death_events).
            ///
            /// `mesh` supplies the precomputed
            /// [`MeshSampleData`](crate::shape::MeshSampleData) for a
            /// `MeshSurface` emitter, resolved + cached from the
            /// [`AssetServer`](acacia_loader::AssetServer) by the ECS simulate
            /// system (the same data the GPU prepare path resolves). It is `None`
            /// for non-mesh shapes, for the 2D emitter (no mesh-surface variant),
            /// and while the mesh is still loading — in which case `MeshSurface`
            /// takes the Point fallback, matching the GPU's no-triangles path.
            // The inputs (distance / visibility / budget / mesh) are each
            // independent simulation drivers; bundling them into a struct would
            // only move the boilerplate to call sites (mirrors the spawn.rs
            // `#[allow]`).
            #[allow(clippy::too_many_arguments)]
            pub fn simulate_step_with<R>(
                &mut self,
                effect: &ParticleEffect,
                dt: f32,
                world_pos: $vec,
                rotate: R,
                distance: Option<f32>,
                visible: bool,
                budget: Option<&mut crate::budget::VfxBudget>,
                mesh: Option<&crate::shape::MeshSampleData>,
            )
            where
                R: Fn($vec) -> $vec,
            {
                self.simulate_step_with_collision(
                    effect,
                    dt,
                    world_pos,
                    rotate,
                    distance,
                    visible,
                    budget,
                    mesh,
                    None,
                );
            }

            /// Advance this emitter's simulation by `dt`, with optional event
            /// collision provider wiring.
            ///
            /// This is the ECS-facing entry point. It keeps the public
            /// [`simulate_step_with`](Self::simulate_step_with) signature
            /// stable for tests and direct callers while allowing the engine
            /// systems to feed physics-backed collision queries when
            /// [`EventConfig::collision`](crate::events::EventConfig::collision)
            /// is enabled.
            #[allow(clippy::too_many_arguments)]
            pub fn simulate_step_with_collision<R>(
                &mut self,
                effect: &ParticleEffect,
                dt: f32,
                world_pos: $vec,
                rotate: R,
                distance: Option<f32>,
                visible: bool,
                budget: Option<&mut crate::budget::VfxBudget>,
                mesh: Option<&crate::shape::MeshSampleData>,
                collision_provider: Option<&dyn crate::events::CollisionProvider>,
            )
            where
                R: Fn($vec) -> $vec,
            {
                let shape = effect.shape.$shape_method();
                let modifiers = effect.$modifiers_method();
                let sample = $sampler(shape, mesh);

                // Clear every step so these buffers describe the most recent
                // simulation only; keep collection opt-in to avoid hot-path work.
                self.death_events.clear();
                self.collision_events.clear();
                let want_death = effect.events.death;
                let death_events = if want_death {
                    Some(&mut self.death_events)
                } else {
                    None
                };
                let want_collision = effect.events.collision && collision_provider.is_some();
                let collision_events = if want_collision {
                    Some(&mut self.collision_events)
                } else {
                    None
                };

                let state = crate::simulate::SimulateState {
                    particles: &mut self.particles,
                    accumulator: &mut self.accumulator,
                    elapsed: &mut self.elapsed,
                    pending_emit: &mut self.pending_emit,
                    last_world_pos: &mut self.last_world_pos,
                    death_events,
                    collision_events,
                };
                let inputs = crate::simulate::EmitterInputs {
                    effect,
                    modifiers: &modifiers,
                    sample,
                    rotate,
                    max_particles: self.max_particles,
                    backend: self.backend,
                    state: self.state,
                    seed: self.seed,
                    world_pos,
                    distance,
                    visible,
                    budget,
                    collision_provider,
                };
                crate::simulate::simulate_emitter(state, inputs, dt);
            }

            /// Read the death events captured by the most recent simulate step
            /// (empty unless the effect enables death events).
            pub fn death_events(&self) -> &[crate::events::ParticleDeathEvent] {
                &self.death_events
            }

            /// Take (drain) the death events captured by the most recent
            /// simulate step, leaving the internal buffer empty.
            ///
            /// The ECS systems call this and forward the events into an
            /// [`EventWriter`](acacia_ecs::EventWriter); call it once per frame
            /// after simulation.
            pub fn take_death_events(&mut self) -> Vec<crate::events::ParticleDeathEvent> {
                self.death_events.drain(..).collect()
            }

            pub(crate) fn drain_death_events(
                &mut self,
            ) -> std::vec::Drain<'_, crate::events::ParticleDeathEvent> {
                self.death_events.drain(..)
            }

            /// Read the collision events captured by the most recent simulate
            /// step (empty unless the effect enables collision events and a
            /// provider reports hits).
            pub fn collision_events(&self) -> &[crate::events::ParticleCollisionEvent] {
                &self.collision_events
            }

            /// Take (drain) the collision events captured by the most recent
            /// simulate step, leaving the internal buffer empty.
            pub fn take_collision_events(&mut self) -> Vec<crate::events::ParticleCollisionEvent> {
                self.collision_events.drain(..).collect()
            }

            pub(crate) fn drain_collision_events(
                &mut self,
            ) -> std::vec::Drain<'_, crate::events::ParticleCollisionEvent> {
                self.collision_events.drain(..)
            }

            /// Advance the **GPU** emitter's CPU-side bookkeeping by `dt` and
            /// return how many particles the GPU spawn kernel should emit this
            /// frame.
            ///
            /// The CPU still owns spawn-count math, bursts, and emitter
            /// lifecycle on the GPU backend (spec §10); only the per-particle
            /// work runs on the GPU. This reuses the exact same accumulator and
            /// burst-window arithmetic as the CPU path
            /// ([`spawn::rate_spawn_count`](crate::spawn::rate_spawn_count) /
            /// [`spawn::burst_spawn_count`](crate::spawn::burst_spawn_count)), so
            /// both backends release identical counts for a given timeline.
            ///
            /// Advances `elapsed`, the rate `accumulator`, and drains
            /// `pending_emit`; returns [`None`] for a non-simulating emitter
            /// (not `Playing`, not `Gpu`, or frozen by off-screen culling). The
            /// returned count is clamped by distance LOD and the optional global
            /// [`budget`](crate::budget::VfxBudget) (existing GPU particles are
            /// never killed to make room), then the caller clamps it again to
            /// the GPU buffer's free slots.
            #[allow(clippy::too_many_arguments)]
            pub fn gpu_spawn_step(
                &mut self,
                effect: &ParticleEffect,
                dt: f32,
                world_pos: $vec,
                distance: Option<f32>,
                visible: bool,
                budget: Option<&mut crate::budget::VfxBudget>,
            ) -> Option<GpuSpawnStep<$vec>> {
                let frozen = !crate::budget::should_simulate_while_culled(
                    visible,
                    &effect.culling,
                );
                if self.backend != ParticleBackend::Gpu
                    || self.state != EmitterState::Playing
                    || frozen
                {
                    // Keep last position current so emitter velocity doesn't
                    // spike on resume (mirrors the CPU path).
                    self.last_world_pos = Some(world_pos);
                    return None;
                }

                // Sanitize dt exactly like the CPU sim (`simulate_emitter`):
                // `Time::delta_secs()` is neither finite-guaranteed nor
                // upper-bounded, so drop non-finite deltas to 0 and clamp the
                // rest to `[0, MAX_DELTA_SECS]`, then SKIP the whole step when
                // nothing advances. Skipping `dt <= 0.0` also makes the engine's
                // dt==0 first frame a no-op, so `elapsed_prev == 0.0` (the
                // burst-start signal) is true only on the first frame that
                // actually advances time — a `time:0` burst fires exactly once
                // across the dt==0 first frame + the following real frame (the
                // GPU analogue of the CPU `at_emission_start` fix; the CPU keys
                // off its empty buffer, which the CPU can't read for GPU slots).
                let dt = if dt.is_finite() {
                    dt.clamp(0.0, crate::simulate::MAX_DELTA_SECS)
                } else {
                    0.0
                };
                if dt <= 0.0 {
                    // No time passes: keep last_world_pos current (no velocity
                    // spike next real step) and emit nothing this frame.
                    self.last_world_pos = Some(world_pos);
                    return None;
                }

                let elapsed_prev = self.elapsed;
                self.elapsed += dt;
                let elapsed_now = self.elapsed;
                let include_burst_start = elapsed_prev == 0.0;

                let world_vel = match (self.last_world_pos, dt > 0.0) {
                    (Some(last), true) => {
                        (world_pos + last * -1.0) * (1.0 / dt)
                    }
                    _ => <$vec as crate::buffer::ParticleVec>::zero(),
                };
                self.last_world_pos = Some(world_pos);

                // Continuous rate (LOD-scaled) + bursts + drained scripted emits.
                let lod_scale = match (&effect.lod, distance) {
                    (Some(lod), Some(distance)) => {
                        crate::lod::lod_spawn_scale(distance, lod)
                    }
                    _ => 1.0,
                };
                let rate = crate::spawn::rate_spawn_count(
                    &mut self.accumulator,
                    effect.spawn_rate * lod_scale,
                    dt,
                );
                let bursts = crate::spawn::burst_spawn_count(
                    &effect.bursts,
                    elapsed_prev,
                    elapsed_now,
                    include_burst_start,
                );
                let pending = self.pending_emit;
                self.pending_emit = 0;

                let mut want = rate
                    .saturating_add(bursts)
                    .saturating_add(pending);

                // Global budget clamp (spawns only; never kills existing).
                if let Some(budget) = budget {
                    want = budget.reserve(want);
                }

                Some(GpuSpawnStep {
                    spawn_count: want,
                    world_pos,
                    world_vel,
                    elapsed: elapsed_now,
                    elapsed_prev,
                    seed: self.seed,
                })
            }
        }
    };
}

/// Result of [`ParticleEmitter::gpu_spawn_step`] (and the 2D analogue): the
/// CPU-computed inputs the GPU spawn/simulate kernels need this frame.
///
/// Bundles the spawn count with the emitter transform/velocity and timeline so
/// the orchestrator can fill the GPU `SimParams` uniform without re-reading the
/// emitter's private runtime state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuSpawnStep<V> {
    /// Particles the GPU spawn kernel should emit this frame (pre-clamped to the
    /// LOD/global budget; the caller still clamps to GPU free slots).
    pub spawn_count: u32,
    /// Emitter world position this frame (spawn origin).
    pub world_pos: V,
    /// Emitter velocity this frame (for inherited-velocity).
    pub world_vel: V,
    /// Total seconds the emitter has been alive AFTER this step's `dt`
    /// (`elapsed_now`). Drives time-scrolling noise (matches the CPU
    /// `ModifierContext.elapsed`).
    pub elapsed: f32,
    /// Total seconds the emitter had been alive BEFORE this step's `dt`
    /// (`elapsed_prev`). Folded into the per-frame spawn RNG stream so
    /// consecutive frames draw distinct spawn randomness, mirroring the CPU
    /// `Rng::new(seed + elapsed_to_stream(elapsed_prev))`.
    pub elapsed_prev: f32,
    /// Deterministic RNG seed for spawn streams.
    pub seed: u64,
}

const fn default_true() -> bool {
    true
}

define_emitter! {
    /// Owns a [`ParticleBuffer<Vec3>`] and runs in the 3D particle phases.
    ParticleEmitter, Vec3, "3D",
    shadow = ParticleEmitterAuthored = "ParticleEmitterAuthored",
    shape_method = to_shape_3d,
    modifiers_method = modifiers_3d,
    sampler = crate::simulate::sample_shape_3d
}

#[cfg(feature = "particles2d")]
define_emitter! {
    /// Owns a [`ParticleBuffer<Vec2>`] and runs in the 2D particle phases.
    ParticleEmitter2D, Vec2, "2D",
    shadow = ParticleEmitter2DAuthored = "ParticleEmitter2DAuthored",
    shape_method = to_shape_2d,
    modifiers_method = modifiers_2d,
    sampler = crate::simulate::sample_shape_2d
}

// Marker impls so emitter buffers/effects can satisfy resource bounds in later
// units if needed; the components themselves are registered via the `Component`
// derive above.
const _: () = {
    fn _assert_resource<T: Resource>() {}
    fn _check() {
        _assert_resource::<ParticleEffect>();
    }
};

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    #[test]
    fn emitter_state_default_is_playing() {
        assert_eq!(EmitterState::default(), EmitterState::Playing);
    }

    #[test]
    fn backend_default_is_cpu() {
        assert_eq!(ParticleBackend::default(), ParticleBackend::Cpu);
    }

    #[test]
    fn new_records_effect_id_and_starts_playing() {
        let id = AssetId::new();
        let emitter = ParticleEmitter::new(Handle::new(id));
        assert_eq!(emitter.effect.id(), id);
        assert!(emitter.is_playing());
        assert!(!emitter.is_paused());
        assert!(emitter.auto_play);
        assert_eq!(emitter.particle_count(), 0);
    }

    #[test]
    fn taking_event_buffers_preserves_internal_capacity() {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));

        emitter.death_events.reserve(4);
        let death_capacity = emitter.death_events.capacity();
        emitter
            .death_events
            .push(crate::events::ParticleDeathEvent {
                position: Vec3::ONE,
                velocity: Vec3::ZERO,
                lifetime: 1.0,
            });

        let deaths = emitter.take_death_events();
        assert_eq!(deaths.len(), 1);
        assert!(emitter.death_events.is_empty());
        assert_eq!(emitter.death_events.capacity(), death_capacity);

        emitter.collision_events.reserve(4);
        let collision_capacity = emitter.collision_events.capacity();
        emitter
            .collision_events
            .push(crate::events::ParticleCollisionEvent {
                position: Vec3::ZERO,
                normal: Vec3::Y,
                collided: None,
            });

        let collisions = emitter.take_collision_events();
        assert_eq!(collisions.len(), 1);
        assert!(emitter.collision_events.is_empty());
        assert_eq!(emitter.collision_events.capacity(), collision_capacity);
    }

    #[test]
    fn draining_event_buffers_preserves_internal_capacity() {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));

        emitter.death_events.reserve(4);
        let death_capacity = emitter.death_events.capacity();
        emitter
            .death_events
            .push(crate::events::ParticleDeathEvent {
                position: Vec3::ONE,
                velocity: Vec3::ZERO,
                lifetime: 1.0,
            });

        let deaths = emitter.drain_death_events().count();
        assert_eq!(deaths, 1);
        assert!(emitter.death_events.is_empty());
        assert_eq!(emitter.death_events.capacity(), death_capacity);

        emitter.collision_events.reserve(4);
        let collision_capacity = emitter.collision_events.capacity();
        emitter
            .collision_events
            .push(crate::events::ParticleCollisionEvent {
                position: Vec3::ZERO,
                normal: Vec3::Y,
                collided: None,
            });

        let collisions = emitter.drain_collision_events().count();
        assert_eq!(collisions, 1);
        assert!(emitter.collision_events.is_empty());
        assert_eq!(emitter.collision_events.capacity(), collision_capacity);
    }

    #[test]
    fn state_machine_play_pause_stop_restart() {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 16;

        // new -> playing
        assert!(emitter.is_playing());

        // emit queues particles for the next simulate step (no immediate spawn).
        emitter.emit(4);
        assert_eq!(emitter.pending_emit(), 4);
        emitter.pause();
        assert!(emitter.is_paused());
        assert!(!emitter.is_playing());
        // Pause retains both live particles and the pending queue.
        assert_eq!(emitter.pending_emit(), 4);

        // stop -> not playing, particles cleared and pending queue reset.
        emitter.stop();
        assert!(!emitter.is_playing());
        assert_eq!(emitter.state(), EmitterState::Stopped);
        assert_eq!(emitter.particle_count(), 0);
        assert_eq!(emitter.pending_emit(), 0);

        // emit while stopped is a no-op.
        emitter.emit(4);
        assert_eq!(emitter.pending_emit(), 0);

        // restart -> playing again.
        emitter.restart();
        assert!(emitter.is_playing());
        assert_eq!(emitter.particle_count(), 0);
        emitter.emit(2);
        assert_eq!(emitter.pending_emit(), 2);
    }

    #[test]
    fn emit_queues_pending_and_accumulates() {
        let mut emitter = ParticleEmitter2D::new(Handle::new(AssetId::new()));
        emitter.max_particles = 5;
        // emit no longer spawns directly; it accumulates a pending count that
        // the simulate step drains (and caps at max_particles).
        emitter.emit(10);
        assert_eq!(emitter.particle_count(), 0);
        assert_eq!(emitter.pending_emit(), 10);
        // Repeated calls in one frame add up.
        emitter.emit(3);
        assert_eq!(emitter.pending_emit(), 13);
    }

    #[test]
    fn emit_while_stopped_queues_nothing() {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.stop();
        emitter.emit(4);
        assert_eq!(emitter.pending_emit(), 0);
    }

    #[test]
    fn clear_resets_particles_accumulator_and_pending() {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 8;
        emitter.emit(3);
        emitter.clear();
        assert_eq!(emitter.particle_count(), 0);
        assert_eq!(emitter.pending_emit(), 0);
    }

    #[test]
    fn emitter_2d_constructs_and_plays() {
        let id = AssetId::new();
        let emitter = ParticleEmitter2D::new(Handle::new(id));
        assert_eq!(emitter.effect.id(), id);
        assert!(emitter.is_playing());
    }

    #[test]
    fn emitter_serde_round_trip_authored_fields() {
        let id = AssetId::new();
        let mut emitter = ParticleEmitter::from_ref(AssetRef::new(id));
        emitter.backend = ParticleBackend::Gpu;
        emitter.seed = 42;
        emitter.max_particles = 512;
        emitter.auto_play = false;

        let json = serde_json::to_string(&emitter).expect("serialize");
        let parsed: ParticleEmitter = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.effect.id(), id);
        assert_eq!(parsed.backend, ParticleBackend::Gpu);
        assert_eq!(parsed.seed, 42);
        assert_eq!(parsed.max_particles, 512);
        assert!(!parsed.auto_play);
        // Runtime-only fields rebuild from the authored data: `auto_play = false`
        // deserializes to a Stopped (non-playing) emitter, not Playing.
        assert_eq!(parsed.particle_count(), 0);
        assert!(!parsed.is_playing());
        assert_eq!(parsed.state(), EmitterState::Stopped);
    }

    #[test]
    fn auto_play_true_default_starts_playing() {
        // The default (and `new`/`from_ref`) keep auto_play = true -> Playing.
        let emitter = ParticleEmitter::default();
        assert!(emitter.auto_play);
        assert!(emitter.is_playing());
        assert_eq!(emitter.state(), EmitterState::Playing);
    }

    /// Round-trip an emitter through JSON with `auto_play` set as requested.
    /// Serializing a real emitter avoids hardcoding the (Uuid-string) `effect`
    /// wire format; the runtime `state` is rebuilt from `auto_play` on the way
    /// back in.
    fn deserialize_emitter_with_auto_play(auto_play: bool) -> ParticleEmitter {
        let mut emitter = ParticleEmitter::default();
        emitter.auto_play = auto_play;
        let json = serde_json::to_string(&emitter).expect("serialize");
        serde_json::from_str(&json).expect("deserialize")
    }

    #[test]
    fn auto_play_false_deserializes_to_non_playing() {
        // A node/asset authored with auto_play = false must NOT auto-start: it
        // deserializes straight into a non-playing (Stopped) state.
        let emitter = deserialize_emitter_with_auto_play(false);
        assert!(!emitter.auto_play);
        assert!(!emitter.is_playing());
        assert_eq!(emitter.state(), EmitterState::Stopped);
    }

    #[test]
    fn auto_play_false_emits_nothing_until_play() {
        // Build an auto_play = false emitter (via the serialized path) and an
        // effect that would spawn briskly. Until Play() is called the simulate
        // step is gated off, so no particles appear; after Play() it emits.
        let mut emitter = deserialize_emitter_with_auto_play(false);
        emitter.max_particles = 64;
        let effect = ParticleEffect {
            spawn_rate: 100.0,
            speed_range: (1.0, 1.0),
            lifetime_range: (1000.0, 1000.0),
            max_particles: 64,
            ..Default::default()
        };

        // Not playing -> simulate is a no-op, nothing spawns.
        assert!(!emitter.is_playing());
        emitter.simulate_step(&effect, 0.1, Vec3::ZERO, |v| v);
        assert_eq!(emitter.particle_count(), 0);

        // After Play() the emitter spawns on the next step.
        emitter.play();
        assert!(emitter.is_playing());
        emitter.simulate_step(&effect, 0.1, Vec3::ZERO, |v| v);
        assert!(emitter.particle_count() > 0);
    }

    #[test]
    fn auto_play_true_emits_immediately() {
        // The default auto_play = true emitter spawns on the first step without
        // any explicit Play() call.
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 64;
        assert!(emitter.is_playing());
        let effect = ParticleEffect {
            spawn_rate: 100.0,
            speed_range: (1.0, 1.0),
            lifetime_range: (1000.0, 1000.0),
            max_particles: 64,
            ..Default::default()
        };
        emitter.simulate_step(&effect, 0.1, Vec3::ZERO, |v| v);
        assert!(emitter.particle_count() > 0);
    }

    // -----------------------------------------------------------------------
    // GPU spawn step (CPU-side spawn-count bookkeeping for the GPU backend)
    // -----------------------------------------------------------------------

    fn gpu_point_effect(spawn_rate: f32) -> ParticleEffect {
        ParticleEffect {
            spawn_rate,
            speed_range: (1.0, 1.0),
            lifetime_range: (1000.0, 1000.0),
            max_particles: 1000,
            ..Default::default()
        }
    }

    #[test]
    fn gpu_spawn_step_none_for_cpu_backend() {
        // The GPU spawn step only drives Gpu-backed emitters.
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        assert_eq!(emitter.backend, ParticleBackend::Cpu);
        let effect = gpu_point_effect(100.0);
        assert!(emitter
            .gpu_spawn_step(&effect, 0.1, Vec3::ZERO, None, true, None)
            .is_none());
    }

    #[test]
    fn gpu_spawn_step_counts_match_cpu_rate() {
        // rate 100, dt 0.01 => exactly 1 spawn per step (same arithmetic as the
        // CPU spawn_rate accumulator), so 100 steps request 100 total.
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        let effect = gpu_point_effect(100.0);

        let mut total = 0u32;
        for _ in 0..100 {
            let step = emitter
                .gpu_spawn_step(&effect, 0.01, Vec3::ZERO, None, true, None)
                .expect("gpu emitter yields a step");
            total += step.spawn_count;
        }
        assert_eq!(total, 100);
    }

    #[test]
    fn gpu_spawn_step_includes_bursts_and_pending() {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        emitter.emit(7); // scripted pending
        let mut effect = gpu_point_effect(0.0);
        effect.bursts = vec![crate::effect::Burst {
            time: 0.0,
            count: 50,
            cycles: 0,
            interval: 0.0,
        }];
        // First step: burst (50) at t=0 + drained pending (7) = 57.
        let step = emitter
            .gpu_spawn_step(&effect, 0.016, Vec3::ZERO, None, true, None)
            .unwrap();
        assert_eq!(step.spawn_count, 57);
        assert_eq!(emitter.pending_emit(), 0);
        // Next step: no rate, burst already fired -> 0.
        let step2 = emitter
            .gpu_spawn_step(&effect, 0.016, Vec3::ZERO, None, true, None)
            .unwrap();
        assert_eq!(step2.spawn_count, 0);
    }

    #[test]
    fn gpu_spawn_step_clamped_by_budget() {
        // A tight global budget caps the GPU spawn count (existing particles are
        // never killed; only spawns are throttled — same rule as the CPU path).
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        let effect = gpu_point_effect(1000.0); // wants 100 at dt 0.1

        let mut budget = crate::budget::VfxBudget::with_global_budget(30);
        budget.begin_frame();
        let step = emitter
            .gpu_spawn_step(&effect, 0.1, Vec3::ZERO, None, true, Some(&mut budget))
            .unwrap();
        // Clamped to the 30 the budget allows.
        assert_eq!(step.spawn_count, 30);
        assert_eq!(budget.frame_remaining(), 0);
    }

    #[test]
    fn gpu_spawn_step_paused_returns_none() {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        emitter.pause();
        let effect = gpu_point_effect(100.0);
        assert!(emitter
            .gpu_spawn_step(&effect, 0.1, Vec3::ZERO, None, true, None)
            .is_none());
    }

    #[test]
    fn gpu_spawn_step_frozen_when_culled_offscreen_disabled() {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        let mut effect = gpu_point_effect(100.0);
        effect.culling.simulate_off_screen = false;
        // Culled (visible = false) + off-screen sim disabled -> frozen (None).
        assert!(emitter
            .gpu_spawn_step(&effect, 0.1, Vec3::ZERO, None, false, None)
            .is_none());
        assert_eq!(emitter.elapsed(), 0.0);
    }

    #[test]
    fn gpu_spawn_step_time_zero_burst_fires_once_across_zero_dt_first_frame() {
        // Regression (GPU-side S3): the engine delivers dt == 0 on the very first
        // frame, so `elapsed` stays 0 across the first two steps. A one-shot
        // `time: 0` burst must fire exactly N total (not 2N): the dt==0 first
        // frame is SKIPPED (no spawn), and the following real frame fires it once.
        const N: u32 = 50;
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        let mut effect = gpu_point_effect(0.0); // no continuous rate
        effect.bursts = vec![crate::effect::Burst {
            time: 0.0,
            count: N,
            cycles: 0,
            interval: 0.0,
        }];

        // First frame: dt == 0 (the real first-frame delta). Skipped entirely:
        // no step yielded, nothing spawned, elapsed untouched.
        assert!(
            emitter
                .gpu_spawn_step(&effect, 0.0, Vec3::ZERO, None, true, None)
                .is_none(),
            "dt==0 first frame must be skipped (no spawn)"
        );
        assert_eq!(
            emitter.elapsed(),
            0.0,
            "skipped dt==0 must not advance elapsed"
        );

        // Second frame: dt > 0, elapsed still 0 going in -> the burst fires once.
        let step = emitter
            .gpu_spawn_step(&effect, 0.016, Vec3::ZERO, None, true, None)
            .expect("first advancing frame yields a step");
        assert_eq!(step.spawn_count, N, "time:0 burst must fire exactly once");

        // Third frame: elapsed > 0 now, the one-shot burst never re-fires.
        let step3 = emitter
            .gpu_spawn_step(&effect, 0.016, Vec3::ZERO, None, true, None)
            .expect("step");
        assert_eq!(step3.spawn_count, 0, "one-shot burst must not re-fire");
    }

    #[test]
    fn gpu_spawn_step_skips_non_positive_dt_preserving_state() {
        // dt <= 0 (and non-finite) is skipped without draining pending or
        // advancing elapsed/accumulator — mirrors the CPU sim's dt guard.
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        emitter.emit(9); // scripted pending must survive a skipped step
        let effect = gpu_point_effect(1000.0); // would spawn ~16 at dt 0.016

        for bad in [0.0_f32, -0.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(
                emitter
                    .gpu_spawn_step(&effect, bad, Vec3::ZERO, None, true, None)
                    .is_none(),
                "dt = {bad} must skip (no step)"
            );
            assert_eq!(
                emitter.elapsed(),
                0.0,
                "elapsed must be untouched (dt={bad})"
            );
            assert_eq!(
                emitter.pending_emit(),
                9,
                "pending_emit must survive a skipped step (dt={bad})"
            );
        }

        // The first real step then spawns the rate (16) + the preserved pending (9).
        let step = emitter
            .gpu_spawn_step(&effect, 0.016, Vec3::ZERO, None, true, None)
            .expect("real step yields work");
        assert_eq!(step.spawn_count, 16 + 9);
        assert_eq!(emitter.pending_emit(), 0);
    }

    #[test]
    fn gpu_spawn_step_clamps_huge_dt() {
        // A huge dt (post-hitch) is clamped to MAX_DELTA_SECS so elapsed advances
        // by at most the cap, not the raw delta.
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        let effect = gpu_point_effect(0.0);
        let step = emitter
            .gpu_spawn_step(&effect, 1000.0, Vec3::ZERO, None, true, None)
            .expect("step");
        assert_eq!(step.elapsed, crate::simulate::MAX_DELTA_SECS);
        assert_eq!(emitter.elapsed(), crate::simulate::MAX_DELTA_SECS);
    }
}

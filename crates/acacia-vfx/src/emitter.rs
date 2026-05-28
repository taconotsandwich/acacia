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
//! `acacia-sprite` store asset references in their serde components. The
//! ergonomic [`new`](ParticleEmitter::new) constructor still accepts a
//! `Handle<ParticleEffect>` and records its id; the asset system resolves the
//! id back into a live handle when simulation needs the effect data.

use acacia_core::{AssetRef, Resource};
use acacia_loader::Handle;
use glam::{Vec2, Vec3};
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
        shape_method = $shape_method:ident,
        modifiers_method = $modifiers_method:ident,
        sampler = $sampler:path
    ) => {
        $(#[$meta])*
        #[doc = concat!("A ", $doc_dim, " particle emitter component.")]
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize, acacia_ecs::Component)]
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
        }

        impl Default for $name {
            fn default() -> Self {
                Self {
                    effect: AssetRef::nil(),
                    backend: ParticleBackend::Cpu,
                    seed: 0,
                    max_particles: 1000,
                    auto_play: true,
                    particles: ParticleBuffer::default(),
                    accumulator: 0.0,
                    elapsed: 0.0,
                    state: EmitterState::Playing,
                    pending_emit: 0,
                    last_world_pos: None,
                    death_events: Vec::new(),
                }
            }
        }

        impl $name {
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
                self.simulate_step_with(effect, dt, world_pos, rotate, None, true, None);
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
            // The inputs (distance / visibility / budget) are each independent
            // simulation drivers; bundling them into a struct would only move the
            // boilerplate to call sites (mirrors the spawn.rs `#[allow]`).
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
            )
            where
                R: Fn($vec) -> $vec,
            {
                let shape = effect.shape.$shape_method();
                let modifiers = effect.$modifiers_method();
                let sample = $sampler(shape);

                // Only allocate/collect death events when the effect opts in.
                let want_death = effect.events.death;
                if want_death {
                    self.death_events.clear();
                }
                let death_events = if want_death {
                    Some(&mut self.death_events)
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
                std::mem::take(&mut self.death_events)
            }
        }
    };
}

const fn default_true() -> bool {
    true
}

define_emitter! {
    /// Owns a [`ParticleBuffer<Vec3>`] and runs in the 3D particle phases.
    ParticleEmitter, Vec3, "3D",
    shape_method = to_shape_3d,
    modifiers_method = modifiers_3d,
    sampler = crate::simulate::sample_shape_3d
}

define_emitter! {
    /// Owns a [`ParticleBuffer<Vec2>`] and runs in the 2D particle phases.
    ParticleEmitter2D, Vec2, "2D",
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
        // Runtime-only fields rebuild to defaults.
        assert_eq!(parsed.particle_count(), 0);
        assert!(parsed.is_playing());
    }
}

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
        $name:ident, $vec:ty, $doc_dim:literal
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
            }

            /// Immediately spawn up to `count` particles.
            ///
            /// Minimal placeholder: pushes zero-initialized particles (origin
            /// position, zero velocity, unit lifetime) up to the buffer
            /// capacity. The simulate unit replaces this with shape sampling,
            /// the effect's speed/lifetime ranges, and seeded RNG. Spawning is
            /// skipped while [`EmitterState::Stopped`].
            ///
            /// The backing [`ParticleBuffer`] is lazily sized to
            /// [`max_particles`](Self::max_particles) on first use (the default
            /// buffer has zero capacity). Reallocation only happens while the
            /// buffer is empty, so no live particles are lost.
            pub fn emit(&mut self, count: u32) {
                if self.state == EmitterState::Stopped {
                    return;
                }
                self.ensure_capacity();
                for _ in 0..count {
                    if self
                        .particles
                        .push(<$vec>::default(), <$vec>::default(), 1.0)
                        .is_none()
                    {
                        // Buffer full.
                        break;
                    }
                }
            }

            /// Ensure the particle buffer can hold up to `max_particles`.
            ///
            /// Only reallocates when the buffer is empty and undersized, so it
            /// never discards live particles. A `max_particles` of zero leaves
            /// the buffer untouched (nothing can spawn).
            fn ensure_capacity(&mut self) {
                if self.max_particles == 0 {
                    return;
                }
                if self.particles.is_empty() && self.particles.capacity() < self.max_particles {
                    self.particles = ParticleBuffer::with_capacity(self.max_particles);
                }
            }
        }
    };
}

const fn default_true() -> bool {
    true
}

define_emitter! {
    /// Owns a [`ParticleBuffer<Vec3>`] and runs in the 3D particle phases.
    ParticleEmitter, Vec3, "3D"
}

define_emitter! {
    /// Owns a [`ParticleBuffer<Vec2>`] and runs in the 2D particle phases.
    ParticleEmitter2D, Vec2, "2D"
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

        // emit some particles, then pause -> paused, particles retained
        emitter.emit(4);
        assert_eq!(emitter.particle_count(), 4);
        emitter.pause();
        assert!(emitter.is_paused());
        assert!(!emitter.is_playing());
        assert_eq!(emitter.particle_count(), 4);

        // stop -> not playing, particle count 0
        emitter.stop();
        assert!(!emitter.is_playing());
        assert_eq!(emitter.state(), EmitterState::Stopped);
        assert_eq!(emitter.particle_count(), 0);

        // emit while stopped is a no-op
        emitter.emit(4);
        assert_eq!(emitter.particle_count(), 0);

        // restart -> playing again
        emitter.restart();
        assert!(emitter.is_playing());
        assert_eq!(emitter.particle_count(), 0);
        emitter.emit(2);
        assert_eq!(emitter.particle_count(), 2);
    }

    #[test]
    fn emit_respects_buffer_capacity() {
        let mut emitter = ParticleEmitter2D::new(Handle::new(AssetId::new()));
        // The buffer is lazily sized to `max_particles` on first emit; spawning
        // beyond the cap is dropped.
        emitter.max_particles = 5;
        emitter.emit(10);
        assert_eq!(emitter.particle_count(), 5);
    }

    #[test]
    fn emit_with_zero_max_particles_spawns_nothing() {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 0;
        emitter.emit(4);
        assert_eq!(emitter.particle_count(), 0);
    }

    #[test]
    fn clear_resets_particles_and_accumulator() {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 8;
        emitter.emit(3);
        emitter.clear();
        assert_eq!(emitter.particle_count(), 0);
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

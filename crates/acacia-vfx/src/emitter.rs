//! Particle system ECS components and their playback state machine.
//!
//! Particles are not individual ECS entities. Each particle system component
//! owns a contiguous [`ParticleBuffer<V>`] of its live particles (SoA layout).
//! There are four concrete components, one per dimension and backend —
//! `CpuParticleSystem3D` and `GpuParticleSystem3D` (`Vec3`),
//! `CpuParticleSystem2D` and `GpuParticleSystem2D` (`Vec2`) — so the
//! public component API stays free of runtime generics (NativeAOT-safe, per
//! the engine conventions) and each backend carries only what it supports.
//!
//! ## Serialization
//!
//! The components derive `serde` so they can appear in node files. The authored
//! fields (`effect`, `seed`, `seed_mode`, `max_particles`,
//! `auto_play`, `simulation_speed`, `sorting_order`, `finished_action` and the
//! parameter overrides) round-trip to disk; the runtime state (particles,
//! timeline, events) is skipped and rebuilt at runtime.
//!
//! ## Lifecycle
//!
//! An emitter is [`Playing`](ParticleSystemState::Playing) while its timeline emits,
//! [`Finishing`](ParticleSystemState::Finishing) once emission ended (its duration
//! ran out, or it was stopped with [`ParticleStopBehavior::StopEmitting`]) and live
//! particles remain, then [`Stopped`](ParticleSystemState::Stopped). Reaching
//! `Stopped` that way is *finishing*: the simulate system sends a
//! dimension-owned finished event
//! and applies the emitter's [`ParticleFinishedAction`]. Emitting into a stopped
//! emitter runs it without its own emission, so it finishes the same way.
//!
//! The effect reference is stored as a serializable [`AssetRef<ParticleEffect>`]
//! (a typed `AssetId` wrapper), *not* a [`acacia_loader::Handle<ParticleEffect>`]: handles are
//! runtime-only and not `serde`-friendly, matching how `acacia-render` /
//! `acacia-render2d` store asset references in their serde components. The
//! ergonomic `new` constructor still accepts a
//! `Handle<ParticleEffect>` and records its id; the asset system resolves the
//! id back into a live handle when simulation needs the effect data.

use serde::{Deserialize, Serialize};

pub(super) mod access;
mod components;
pub(super) mod control;
pub(super) mod core;
pub(super) mod playback;
pub(super) mod runtime;
pub mod system;

// ---------------------------------------------------------------------------
// ParticleSystemState / ParticleBackend
// ---------------------------------------------------------------------------

/// Playback state of an emitter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ParticleSystemState {
    /// Simulating and emitting (the default for a freshly spawned emitter).
    #[default]
    Playing,
    /// Frozen: no simulation and no emission, but particles are retained.
    Paused,
    /// Stopped: nothing simulates or draws, and no particle is alive.
    Stopped,
    /// No longer emitting: the live particles simulate until they die, then
    /// the emitter stops.
    Finishing,
}

impl ParticleSystemState {
    /// The initial playback state implied by an emitter's `auto_play` field.
    ///
    /// `auto_play = true` begins [`Playing`](ParticleSystemState::Playing) (the
    /// default); `auto_play = false` begins [`Stopped`](ParticleSystemState::Stopped)
    /// so the emitter sits idle and emits nothing until `Play()` (or
    /// `restart()`) is called. Centralizing this mapping keeps every emitter
    /// construction path (Default, `from_ref`, FFI `into`, deserialized node
    /// data) from silently ignoring `auto_play`.
    pub const fn from_auto_play(auto_play: bool) -> Self {
        if auto_play {
            ParticleSystemState::Playing
        } else {
            ParticleSystemState::Stopped
        }
    }
}

/// Which simulation backend a particle system runs on.
///
/// The component type decides it (`CpuParticleSystem3D::BACKEND` and
/// the like), so the same [`ParticleEffect`] asset can drive either path;
/// [`ValidationTarget`](crate::ValidationTarget) checks an effect against
/// one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ParticleBackend {
    /// Modifiers run in Rust on the CPU; the instance buffer is uploaded each
    /// frame.
    #[default]
    Cpu,
    /// Spawn parameters are uploaded and compute passes are dispatched on the
    /// GPU.
    Gpu,
}

#[cfg(test)]
#[path = "tests/emitter/mod.rs"]
mod tests;

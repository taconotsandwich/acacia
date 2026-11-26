//! Particle system ECS components and their playback state machine.
//!
//! Particles are not individual ECS entities. Each particle system component
//! owns a contiguous [`ParticleBuffer<V>`] of its live particles (SoA layout).
//! There are four concrete components, one per dimension and backend —
//! [`CpuParticleSystem3D`] and [`GpuParticleSystem3D`] (`Vec3`),
//! [`CpuParticleSystem2D`] and [`GpuParticleSystem2D`] (`Vec2`) — so the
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
//! An emitter is [`Playing`](EmitterState::Playing) while its timeline emits,
//! [`Finishing`](EmitterState::Finishing) once emission ended (its duration
//! ran out, or it was stopped with [`StopBehavior::StopEmitting`]) and live
//! particles remain, then [`Stopped`](EmitterState::Stopped). Reaching
//! `Stopped` that way is *finishing*: the simulate system sends a
//! [`ParticleSystemFinishedEvent`](crate::events::ParticleSystemFinishedEvent)
//! and applies the emitter's [`FinishedAction`]. Emitting into a stopped
//! emitter runs it without its own emission, so it finishes the same way.
//!
//! The effect reference is stored as a serializable [`AssetRef<ParticleEffect>`]
//! (a typed `AssetId` wrapper), *not* a [`Handle<ParticleEffect>`]: handles are
//! runtime-only and not `serde`-friendly, matching how `acacia-render` /
//! `acacia-render2d` store asset references in their serde components. The
//! ergonomic [`new`](CpuParticleSystem3D::new) constructor still accepts a
//! `Handle<ParticleEffect>` and records its id; the asset system resolves the
//! id back into a live handle when simulation needs the effect data.

use std::sync::Arc;

use acacia_core::AssetRef;
use acacia_loader::Handle;
#[cfg(feature = "particles2d")]
use glam::Vec2;
use glam::Vec4;
#[cfg(feature = "particles3d")]
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::buffer::{MAX_PARTICLE_CAPACITY, ParticleBuffer, ParticleInit, TrailTick};
use crate::compiled::{CompiledBurst, CompiledEffect, EvalContext};
use crate::effect::ParticleEffect;
use crate::events::{ParticleCollisionEvent, ParticleDeathEvent};
#[cfg(not(target_arch = "wasm32"))]
use crate::gpu::AliveSample;
use crate::gpu::{GpuChildStep, GpuFramePlan, GpuRunner, GpuTracking};
use crate::parameters::{ParameterDecl, ParameterOverrides, ParameterValue, resolve_parameters};
use crate::random::{ParticleRandom, channel, event_seed, fold_seed, particle_seed};
use crate::simulate::{StepInputs, drive_emitter, sanitize_dt, simulate_emitter};
use crate::space::{EmitterTransform, SimVec};
use crate::sub_emitter::{
    SubEmitterState, TriggerPoint, TriggerSources, advance, release, sub_emitter_seed, sync_states,
};

mod components;
pub mod system;

// ---------------------------------------------------------------------------
// EmitterState / ParticleBackend
// ---------------------------------------------------------------------------

/// Playback state of an emitter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum EmitterState {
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

/// Which simulation backend a particle system runs on.
///
/// The component type decides it ([`CpuParticleSystem3D::BACKEND`] and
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

include!("emitter/control.rs");
include!("emitter/playback.rs");
include!("emitter/core.rs");
include!("emitter/access.rs");
include!("emitter/runtime.rs");

#[cfg(feature = "particles3d")]
crate::define_particle_system! {
    /// Simulates its particles on the CPU, in the 3D particle phases. Game
    /// code can read and write its particles and receives its death and
    /// collision events.
    CpuParticleSystem3D, Vec3, Quat, "3D", Cpu,
    shadow = CpuParticleSystem3DAuthored = "CpuParticleSystem3DAuthored"
}

#[cfg(feature = "particles3d")]
crate::define_particle_system! {
    /// Simulates its particles on the GPU, in the 3D particle phases. Its
    /// particles stay on the device.
    GpuParticleSystem3D, Vec3, Quat, "3D", Gpu,
    shadow = GpuParticleSystem3DAuthored = "GpuParticleSystem3DAuthored"
}

#[cfg(feature = "particles2d")]
crate::define_particle_system! {
    /// Simulates its particles on the CPU, in the 2D particle phases. Game
    /// code can read and write its particles and receives its death and
    /// collision events.
    CpuParticleSystem2D, Vec2, f32, "2D", Cpu,
    shadow = CpuParticleSystem2DAuthored = "CpuParticleSystem2DAuthored"
}

#[cfg(feature = "particles2d")]
crate::define_particle_system! {
    /// Simulates its particles on the GPU, in the 2D particle phases. Its
    /// particles stay on the device.
    GpuParticleSystem2D, Vec2, f32, "2D", Gpu,
    shadow = GpuParticleSystem2DAuthored = "GpuParticleSystem2DAuthored"
}

#[cfg(test)]
#[path = "tests/emitter/mod.rs"]
mod tests;

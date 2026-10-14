//! Particle emitter ECS components and their playback state machine.
//!
//! Particles are not individual ECS entities. Each emitter component owns a
//! contiguous [`ParticleBuffer<V>`] of its live particles (SoA layout). There
//! are two concrete, dimension-specific components — [`ParticleSystem3D`] (3D,
//! `Vec3`) and [`ParticleSystem2D`] (2D, `Vec2`) — so the public component API
//! stays free of runtime generics (NativeAOT-safe, per the engine conventions).
//!
//! ## Serialization
//!
//! The components derive `serde` so they can appear in node files. The authored
//! fields (`effect`, `backend`, `seed`, `max_particles`, `auto_play`) round-trip
//! to disk; the runtime state (particles, timeline, events) is skipped and
//! rebuilt at runtime.
//!
//! The effect reference is stored as a serializable [`AssetRef<ParticleEffect>`]
//! (a typed `AssetId` wrapper), *not* a [`Handle<ParticleEffect>`]: handles are
//! runtime-only and not `serde`-friendly, matching how `acacia-render` /
//! `acacia-render2d` store asset references in their serde components. The
//! ergonomic [`new`](ParticleSystem3D::new) constructor still accepts a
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

use crate::budget::{should_simulate_while_culled, VfxBudget};
use crate::buffer::ParticleBuffer;
use crate::compiled::{CompiledBurst, CompiledEffect, EvalContext};
use crate::effect::ParticleEffect;
use crate::events::{ParticleCollisionEvent, ParticleDeathEvent};
use crate::lod::lod_spawn_scale;
use crate::random::{channel, event_seed, fold_seed, ParticleRandom};
use crate::simulate::{sanitize_dt, simulate_emitter, StepInputs};
use crate::space::{EmitterTransform, SimVec};
use crate::sub_emitter::{
    advance, release, sync_states, SubEmitterState, TriggerPoint, TriggerSources,
};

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

include!("emitter/playback.rs");
include!("emitter/core.rs");
include!("emitter/components.rs");
include!("emitter/simulation.rs");
include!("emitter/sub_emitters.rs");
include!("emitter/runtime.rs");
#[cfg(test)]
#[path = "tests/emitter/mod.rs"]
mod tests;

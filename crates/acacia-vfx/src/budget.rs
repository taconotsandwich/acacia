//! Global particle budget and frustum-culling behavior.
//!
//! Two concerns from the particle spec live here:
//!
//! - **Global particle budget** ([`VfxBudget`]): a cap on the total number of
//!   live particles across *all* emitters (spec §15 "Global Particle Budget" and
//!   §16 "Memory Budget"). A frame-scoped remaining counter is reset each frame
//!   and decremented as emitters report their live counts; new spawns are
//!   clamped so the running total never exceeds the budget. Existing particles
//!   are **never** killed to make room — only spawns are throttled.
//! - **Frustum culling behavior** ([`CullingConfig`]): whether a culled emitter
//!   keeps simulating off-screen. This module owns the *decision* logic; the
//!   simulate systems own the frustum test that feeds it (`simulate/culling.rs`).

use acacia_core::Resource;
use serde::{Deserialize, Serialize};

/// Default global particle budget when [`VfxBudget`] is registered without an
/// explicit value (spec example: `100000`).
pub const DEFAULT_GLOBAL_PARTICLE_BUDGET: u32 = 100_000;

/// Default informational CPU budget in bytes (spec example: `32 MB`).
pub const DEFAULT_CPU_BUDGET_BYTES: u64 = 32 * 1024 * 1024;

/// Default cap on the GPU backend's device memory, in bytes (256 MiB).
pub const DEFAULT_GPU_BUDGET_BYTES: u64 = 256 * 1024 * 1024;

/// Global VFX budget resource, shared by all emitters.
///
/// `global_particle_budget` caps the combined live-particle count; the
/// per-frame [`frame_remaining`](Self::frame_remaining) counter is reset by
/// [`begin_frame`](Self::begin_frame) and drawn down by
/// [`reserve`](Self::reserve)/[`account`](Self::account) as the simulate systems
/// run. `cpu_budget_bytes` is informational/advisory (a later allocator unit
/// uses it to size new buffers); it does not gate spawns here.
///
/// `gpu_budget_bytes` caps the GPU backend's particle buffers. An emitter
/// that does not fit first reclaims the pool of released buffers, then runs
/// with fewer particles, and otherwise stays inactive (with a one-time
/// warning) until memory frees up. It never moves to the CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VfxBudget {
    /// Maximum total live particles across every emitter.
    pub global_particle_budget: u32,
    /// Advisory cap on CPU memory for all particle buffers, in bytes.
    pub cpu_budget_bytes: u64,
    /// Cap on the GPU backend's device memory for particle buffers, in
    /// bytes.
    pub gpu_budget_bytes: u64,
    /// Particles still allowed to be *added* this frame. Reset by
    /// [`begin_frame`](Self::begin_frame); decremented as emitters account for
    /// their live particles and reserve spawns.
    frame_remaining: u32,
}

impl Default for VfxBudget {
    fn default() -> Self {
        Self {
            global_particle_budget: DEFAULT_GLOBAL_PARTICLE_BUDGET,
            cpu_budget_bytes: DEFAULT_CPU_BUDGET_BYTES,
            gpu_budget_bytes: DEFAULT_GPU_BUDGET_BYTES,
            frame_remaining: DEFAULT_GLOBAL_PARTICLE_BUDGET,
        }
    }
}

impl Resource for VfxBudget {}

impl VfxBudget {
    /// Create a budget with the given global particle cap and the default CPU
    /// byte cap. The frame counter starts full.
    pub fn with_global_budget(global_particle_budget: u32) -> Self {
        Self {
            global_particle_budget,
            cpu_budget_bytes: DEFAULT_CPU_BUDGET_BYTES,
            gpu_budget_bytes: DEFAULT_GPU_BUDGET_BYTES,
            frame_remaining: global_particle_budget,
        }
    }

    /// Reset the per-frame remaining counter to the full global budget.
    ///
    /// Called once at the start of the particle simulate pass, before any
    /// emitter is stepped, so each frame starts with the whole budget available.
    #[inline]
    pub fn begin_frame(&mut self) {
        self.frame_remaining = self.global_particle_budget;
    }

    /// Particles still allowed to be added this frame.
    #[inline]
    pub fn frame_remaining(&self) -> u32 {
        self.frame_remaining
    }

    /// Account for `live` particles that already exist in an emitter.
    ///
    /// Subtracts them from this frame's remaining budget *without* spawning
    /// anything — existing particles are never killed, but they do count against
    /// the global cap, so subsequent emitters see less headroom. Saturates at
    /// zero when the existing population already meets or exceeds the budget.
    #[inline]
    pub fn account(&mut self, live: u32) {
        self.frame_remaining = self.frame_remaining.saturating_sub(live);
    }

    /// Clamp a desired spawn `count` to the remaining global budget and reserve
    /// it.
    ///
    /// Returns the number of particles the caller may actually spawn (`<=
    /// count`), and decrements [`frame_remaining`](Self::frame_remaining) by that
    /// amount so later emitters in the same frame see the reduced headroom. When
    /// the budget is exhausted this returns `0` (spawns are throttled to zero;
    /// existing particles are untouched).
    #[inline]
    pub fn reserve(&mut self, count: u32) -> u32 {
        let granted = count.min(self.frame_remaining);
        self.frame_remaining -= granted;
        granted
    }
}

/// Per-emitter culling behavior (stored on [`ParticleEffect`]).
///
/// [`ParticleEffect`]: crate::effect::ParticleEffect
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct CullingConfig {
    /// Keep simulating (advancing `elapsed`, ageing, spawning) while the emitter
    /// is frustum-culled, so particles are in the correct state on re-entry.
    /// When `false`, simulation pauses entirely while culled (the renderer skips
    /// it either way). Defaults to `true` (the spec default).
    #[serde(default = "default_true")]
    pub simulate_off_screen: bool,
}

const fn default_true() -> bool {
    true
}

impl Default for CullingConfig {
    fn default() -> Self {
        Self {
            simulate_off_screen: true,
        }
    }
}

/// Whether an emitter should advance its simulation this frame given its
/// visibility and culling config.
///
/// - Visible emitters always simulate.
/// - Culled emitters simulate only when `simulate_off_screen` is `true`.
///
/// The simulate systems supply `visible` by testing each emitter's bounding
/// sphere against the active camera. With no camera to test against they pass
/// `true`, so headless runs never freeze an emitter.
#[inline]
pub fn should_simulate_while_culled(visible: bool, cfg: &CullingConfig) -> bool {
    visible || cfg.simulate_off_screen
}

#[cfg(test)]
#[path = "tests/budget/mod.rs"]
mod tests;

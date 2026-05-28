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
//!   keeps simulating off-screen. The actual frustum test against the render
//!   crate's visibility bitset is a later integration (see
//!   [`should_simulate_while_culled`] and the simulate-module docs); this module
//!   owns the *decision* logic.

use acacia_core::Resource;
use serde::{Deserialize, Serialize};

/// Default global particle budget when [`VfxBudget`] is registered without an
/// explicit value (spec example: `100000`).
pub const DEFAULT_GLOBAL_PARTICLE_BUDGET: u32 = 100_000;

/// Default informational CPU budget in bytes (spec example: `32 MB`).
pub const DEFAULT_CPU_BUDGET_BYTES: u64 = 32 * 1024 * 1024;

/// Global VFX budget resource, shared by all emitters.
///
/// `global_particle_budget` caps the combined live-particle count; the
/// per-frame [`frame_remaining`](Self::frame_remaining) counter is reset by
/// [`begin_frame`](Self::begin_frame) and drawn down by
/// [`reserve`](Self::reserve)/[`account`](Self::account) as the simulate systems
/// run. `cpu_budget_bytes` is informational/advisory (a later allocator unit
/// uses it to size new buffers); it does not gate spawns here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VfxBudget {
    /// Maximum total live particles across every emitter.
    pub global_particle_budget: u32,
    /// Advisory cap on CPU memory for all particle buffers, in bytes.
    pub cpu_budget_bytes: u64,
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
/// This is the decision the simulate systems apply once a frustum-culling unit
/// supplies the `visible` flag (e.g. from the render crate's `VisibilityBitset`,
/// tested against the emitter's bounding sphere). Until that wiring lands, the
/// systems treat every emitter as visible (documented in the simulate module),
/// so behavior is unchanged.
#[inline]
pub fn should_simulate_while_culled(visible: bool, cfg: &CullingConfig) -> bool {
    visible || cfg.simulate_off_screen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_budget_is_spec_values() {
        let b = VfxBudget::default();
        assert_eq!(b.global_particle_budget, 100_000);
        assert_eq!(b.cpu_budget_bytes, 32 * 1024 * 1024);
        assert_eq!(b.frame_remaining(), 100_000);
    }

    #[test]
    fn begin_frame_refills_remaining() {
        let mut b = VfxBudget::with_global_budget(100);
        b.reserve(40);
        assert_eq!(b.frame_remaining(), 60);
        b.begin_frame();
        assert_eq!(b.frame_remaining(), 100);
    }

    #[test]
    fn reserve_clamps_to_remaining() {
        let mut b = VfxBudget::with_global_budget(10);
        assert_eq!(b.reserve(4), 4);
        assert_eq!(b.frame_remaining(), 6);
        // Asking for more than remains grants only what is left.
        assert_eq!(b.reserve(100), 6);
        assert_eq!(b.frame_remaining(), 0);
        // Exhausted: further requests grant nothing.
        assert_eq!(b.reserve(1), 0);
    }

    #[test]
    fn account_subtracts_existing_without_spawning() {
        let mut b = VfxBudget::with_global_budget(100);
        b.account(30);
        assert_eq!(b.frame_remaining(), 70);
        // Over-accounting saturates at zero rather than underflowing.
        b.account(1000);
        assert_eq!(b.frame_remaining(), 0);
    }

    #[test]
    fn culling_config_default_simulates_off_screen() {
        assert!(CullingConfig::default().simulate_off_screen);
    }

    #[test]
    fn should_simulate_visible_always_true() {
        let on = CullingConfig {
            simulate_off_screen: true,
        };
        let off = CullingConfig {
            simulate_off_screen: false,
        };
        assert!(should_simulate_while_culled(true, &on));
        assert!(should_simulate_while_culled(true, &off));
    }

    #[test]
    fn should_simulate_culled_respects_toggle() {
        let on = CullingConfig {
            simulate_off_screen: true,
        };
        let off = CullingConfig {
            simulate_off_screen: false,
        };
        // Culled + simulate_off_screen => keep simulating.
        assert!(should_simulate_while_culled(false, &on));
        // Culled + paused => freeze.
        assert!(!should_simulate_while_culled(false, &off));
    }

    #[test]
    fn culling_config_round_trips() {
        let cfg = CullingConfig {
            simulate_off_screen: false,
        };
        let toml = toml::to_string(&cfg).expect("serialize");
        let parsed: CullingConfig = toml::from_str(&toml).expect("deserialize");
        assert_eq!(parsed, cfg);
    }
}

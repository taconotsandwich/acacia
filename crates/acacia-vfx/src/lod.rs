//! Distance-based level of detail for particle emitters.
//!
//! An emitter's distance to the camera selects one of three LOD bands (see
//! [the spec](crate::spec#level-of-detail-culling-and-budgets)):
//!
//! | Band    | Distance              | Spawn scale |
//! |---------|-----------------------|-------------|
//! | Full    | `0 ..= near`          | `1.0`       |
//! | Reduced | `near ..= far`        | `factor`    |
//! | Culled  | `> far`               | `0.0`       |
//!
//! [`lod_spawn_scale`] returns the multiplier; the simulate step multiplies the
//! effect's `spawn_rate` by it *before* the fractional accumulator, so a
//! `factor` of `0.5` halves the long-run spawn count. Beyond `far` the scale is
//! `0.0`: nothing new spawns, and the particles already alive finish their
//! lifetimes and keep drawing, so crossing `far` never pops. LOD only scales
//! spawning; whether an off-screen emitter keeps simulating is
//! [`CullingConfig`](crate::CullingConfig)'s concern.
//!
//! LOD is opt-in: [`ParticleEffect::lod`](crate::effect::ParticleEffect) is
//! `None` by default, in which case the simulate step skips the distance
//! computation entirely and spawns at the full rate.

use serde::{Deserialize, Serialize};

/// Distance thresholds and reduction factor for emitter LOD.
///
/// Stored on the effect asset. `near`/`far` are world-space distances from the
/// camera to the emitter; `factor` is the spawn-rate multiplier applied in the
/// `near ..= far` band.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct LodConfig {
    /// Distance below which the emitter runs at full spawn rate.
    pub near: f32,
    /// Distance above which the emitter spawns nothing; its live particles
    /// still finish their lifetimes.
    pub far: f32,
    /// Spawn-rate multiplier applied between `near` and `far` (e.g. `0.5`).
    pub factor: f32,
}

impl Default for LodConfig {
    fn default() -> Self {
        // Effects opt in by setting `lod`; these are the documented defaults.
        Self {
            near: 20.0,
            far: 50.0,
            factor: 0.5,
        }
    }
}

/// Spawn-rate multiplier for an emitter at `distance` under `lod`.
///
/// Boundaries (documented and matched by tests):
///
/// - `distance <= near` → `1.0` (Full).
/// - `near < distance <= far` → `lod.factor` (Reduced).
/// - `distance > far` → `0.0` (Culled).
///
/// The `near` and `far` boundaries themselves take the *less reduced* band:
/// `distance == near` is Full and `distance == far` is Reduced. A degenerate or
/// non-finite `distance` is treated as Culled (`0.0`) so bad transforms fail
/// safe rather than spawning at full rate.
pub fn lod_spawn_scale(distance: f32, lod: &LodConfig) -> f32 {
    if !distance.is_finite() {
        return 0.0;
    }
    if distance <= lod.near {
        1.0
    } else if distance <= lod.far {
        lod.factor
    } else {
        0.0
    }
}

#[cfg(test)]
#[path = "tests/lod/mod.rs"]
mod tests;

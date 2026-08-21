//! [`TerrainBrush`]: shared description used by every sculpt, paint,
//! and hole tool.
//!
//! Spec the design notes §8 "TerrainBrush". A brush is a 2D footprint
//! centred on the cursor with a per-pixel intensity in `[0, 1]` that
//! the tool multiplies into its own effect. Three falloff curves
//! (linear, smoothstep, constant) cover the spec presets; the
//! [`BrushFalloff::Custom`] variant carries a sorted
//! `(distance, intensity)` table for user-defined curves.
//!
//! `Circle` and `Square` shapes share the same falloff curves — the
//! shape only controls how the "is this pixel inside?" test runs.
//! Circle uses Euclidean distance from the centre; Square uses the
//! Chebyshev distance (`max(|dx|, |dy|)`).
//!
//! ## Anti-foot-gun
//!
//! [`MAX_CUSTOM_FALLOFF_SAMPLES`] caps the [`BrushFalloff::Custom`]
//! sample count. A malformed scene file with millions of samples
//! would otherwise let an editor crash by allocating gigabytes of
//! interpolation state. The constructor returns an `Err` rather than
//! truncating silently.

use glam::Vec2;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Hard upper bound on the number of `(distance, intensity)` samples
/// in a [`BrushFalloff::Custom`] curve. 128 is far past any sane
/// editor preset; values past this cap are rejected by
/// [`BrushFalloff::try_custom`] so a hostile preset cannot OOM.
pub const MAX_CUSTOM_FALLOFF_SAMPLES: usize = 128;

/// Description of an editor brush footprint. All tools share the same
/// brush; the tool decides what to do with the per-texel intensity.
///
/// Constructed in the editor UI from the inspector controls (radius
/// slider, strength slider, falloff dropdown, shape toggle — see spec
/// §8 "Editor Inspector").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerrainBrush {
    /// Radius of the brush in world-space metres. Outside this
    /// distance the intensity is always `0.0`.
    pub radius: f32,
    /// Falloff curve from `1.0` at the centre to `0.0` at the edge.
    pub falloff: BrushFalloff,
    /// Per-tick strength multiplier in `[0.0, 1.0]`. Tools typically
    /// multiply this into `intensity * dt` for frame-rate-independent
    /// strokes (spec §8 "Sculpt Tools" table).
    pub strength: f32,
    /// Footprint shape. [`BrushShape::Circle`] is the spec default.
    pub shape: BrushShape,
}

impl TerrainBrush {
    /// Construct a brush with the spec's "Smooth" defaults: 4 m
    /// radius, smoothstep falloff, full strength, circular shape.
    pub fn smooth() -> Self {
        Self {
            radius: 4.0,
            falloff: BrushFalloff::Smooth,
            strength: 1.0,
            shape: BrushShape::Circle,
        }
    }

    /// Compute the brush intensity at `offset_xz` (world-space offset
    /// from the brush centre). Returns a value in `[0.0, 1.0]`.
    /// Equivalent to [`brush_intensity`] called with the brush's own
    /// fields.
    pub fn intensity_at(&self, offset_xz: Vec2) -> f32 {
        brush_intensity(self.radius, &self.falloff, self.shape, offset_xz)
    }
}

/// Falloff curves the brush intensity walks from `1.0` at the centre
/// down to `0.0` at `radius`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum BrushFalloff {
    /// `1.0 - t` where `t = distance / radius`. Sharp edge.
    Linear,
    /// `smoothstep(1, 0, t)`. Soft edge — the spec's
    /// "Smooth" preset and the natural default for sculpt strokes.
    Smooth,
    /// Constant `1.0` everywhere inside the radius. Hard cookie
    /// cutter; useful for hole punching.
    Constant,
    /// User-defined `(distance/radius, intensity)` samples in
    /// monotonically non-decreasing `distance` order. Out-of-range
    /// distances are clamped to the curve's endpoints; queries
    /// between samples are linearly interpolated.
    Custom(Vec<(f32, f32)>),
}

impl BrushFalloff {
    /// Construct a [`BrushFalloff::Custom`] from a slice of samples.
    /// Returns an error when the input is empty, longer than
    /// [`MAX_CUSTOM_FALLOFF_SAMPLES`], contains a non-finite
    /// component, or is not sorted by ascending normalised distance.
    pub fn try_custom(samples: &[(f32, f32)]) -> Result<Self, CustomFalloffError> {
        if samples.is_empty() {
            return Err(CustomFalloffError::Empty);
        }
        if samples.len() > MAX_CUSTOM_FALLOFF_SAMPLES {
            return Err(CustomFalloffError::TooManySamples {
                got: samples.len(),
                max: MAX_CUSTOM_FALLOFF_SAMPLES,
            });
        }
        let mut prev_distance = f32::NEG_INFINITY;
        for (idx, (distance, intensity)) in samples.iter().copied().enumerate() {
            if !distance.is_finite() || !intensity.is_finite() {
                return Err(CustomFalloffError::NonFiniteSample { index: idx });
            }
            if distance < prev_distance {
                return Err(CustomFalloffError::UnsortedDistance { index: idx });
            }
            prev_distance = distance;
        }
        Ok(Self::Custom(samples.to_vec()))
    }

    fn evaluate(&self, normalised_distance: f32) -> f32 {
        // Outside the brush -> zero. Inside, every variant returns
        // a value in `[0, 1]`.
        let t = normalised_distance.clamp(0.0, 1.0);
        match self {
            BrushFalloff::Linear => 1.0 - t,
            BrushFalloff::Smooth => {
                // smoothstep(1, 0, t) == smoothstep(0, 1, 1 - t).
                let u = 1.0 - t;
                u * u * (3.0 - 2.0 * u)
            }
            BrushFalloff::Constant => 1.0,
            BrushFalloff::Custom(samples) => evaluate_custom(samples, t),
        }
    }
}

fn evaluate_custom(samples: &[(f32, f32)], t: f32) -> f32 {
    debug_assert!(!samples.is_empty(), "validated in try_custom");
    if t <= samples[0].0 {
        return samples[0].1;
    }
    if t >= samples[samples.len() - 1].0 {
        return samples[samples.len() - 1].1;
    }
    // Linear search is fine — MAX_CUSTOM_FALLOFF_SAMPLES caps at 128.
    for window in samples.windows(2) {
        let (d0, i0) = window[0];
        let (d1, i1) = window[1];
        if t >= d0 && t <= d1 {
            let span = d1 - d0;
            if span <= f32::EPSILON {
                return i0;
            }
            let alpha = (t - d0) / span;
            return i0 + (i1 - i0) * alpha;
        }
    }
    samples.last().map(|s| s.1).unwrap_or(0.0)
}

/// Errors returned by [`BrushFalloff::try_custom`].
#[derive(Debug, Clone, PartialEq, Error)]
pub enum CustomFalloffError {
    /// The sample list was empty.
    #[error("custom falloff requires at least one sample")]
    Empty,
    /// The sample list exceeded [`MAX_CUSTOM_FALLOFF_SAMPLES`].
    #[error("custom falloff has {got} samples, exceeds maximum of {max}")]
    TooManySamples { got: usize, max: usize },
    /// A sample contained a NaN or infinite component.
    #[error("custom falloff sample {index} contains a non-finite component")]
    NonFiniteSample { index: usize },
    /// Sample at `index` has a smaller distance than the sample
    /// before it.
    #[error("custom falloff samples must be sorted by distance; sample {index} is out of order")]
    UnsortedDistance { index: usize },
}

/// Footprint shape. The intensity curve is identical; the shape only
/// controls which pixels are "inside" the brush.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrushShape {
    /// Euclidean disc — the spec default.
    Circle,
    /// Axis-aligned square (Chebyshev distance).
    Square,
}

/// Per-texel brush intensity. Returns `0.0` outside the brush's
/// footprint and the falloff-evaluated intensity inside. Tools fold
/// the returned value into their own per-texel effect (e.g. multiply
/// it into `strength * dt`).
///
/// `radius` is in the same units as `offset_xz` (typically world
/// metres). A non-positive or non-finite radius produces `0.0` so a
/// malformed brush cannot drive a divide-by-zero in the normalised
/// distance.
pub fn brush_intensity(
    radius: f32,
    falloff: &BrushFalloff,
    shape: BrushShape,
    offset_xz: Vec2,
) -> f32 {
    if !radius.is_finite() || radius <= 0.0 {
        return 0.0;
    }
    if !offset_xz.x.is_finite() || !offset_xz.y.is_finite() {
        return 0.0;
    }
    let distance = match shape {
        BrushShape::Circle => offset_xz.length(),
        BrushShape::Square => offset_xz.x.abs().max(offset_xz.y.abs()),
    };
    if distance >= radius {
        return 0.0;
    }
    falloff.evaluate(distance / radius)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/authoring/brush/mod.rs"]
mod tests;

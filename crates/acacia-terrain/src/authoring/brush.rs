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
mod tests {
    use super::*;

    #[test]
    fn smooth_defaults_match_spec() {
        let b = TerrainBrush::smooth();
        assert_eq!(b.radius, 4.0);
        assert_eq!(b.falloff, BrushFalloff::Smooth);
        assert_eq!(b.strength, 1.0);
        assert_eq!(b.shape, BrushShape::Circle);
    }

    #[test]
    fn linear_falloff_drops_to_zero_at_edge() {
        let b = TerrainBrush {
            radius: 10.0,
            falloff: BrushFalloff::Linear,
            strength: 1.0,
            shape: BrushShape::Circle,
        };
        assert!((b.intensity_at(Vec2::ZERO) - 1.0).abs() < 1e-5);
        assert!((b.intensity_at(Vec2::new(5.0, 0.0)) - 0.5).abs() < 1e-5);
        assert_eq!(b.intensity_at(Vec2::new(10.0, 0.0)), 0.0);
        assert_eq!(b.intensity_at(Vec2::new(100.0, 0.0)), 0.0);
    }

    #[test]
    fn smooth_falloff_is_smoothstep() {
        let b = TerrainBrush {
            radius: 1.0,
            falloff: BrushFalloff::Smooth,
            strength: 1.0,
            shape: BrushShape::Circle,
        };
        // smoothstep(0) = 1, smoothstep(1) = 0, monotonically
        // decreasing, with the half-value at t = 0.5.
        assert!((b.intensity_at(Vec2::ZERO) - 1.0).abs() < 1e-5);
        assert_eq!(b.intensity_at(Vec2::new(1.0, 0.0)), 0.0);
        let mid = b.intensity_at(Vec2::new(0.5, 0.0));
        assert!((mid - 0.5).abs() < 1e-5, "got {mid}");
    }

    #[test]
    fn constant_falloff_returns_one_inside_zero_outside() {
        let b = TerrainBrush {
            radius: 4.0,
            falloff: BrushFalloff::Constant,
            strength: 1.0,
            shape: BrushShape::Circle,
        };
        assert_eq!(b.intensity_at(Vec2::ZERO), 1.0);
        assert_eq!(b.intensity_at(Vec2::new(3.99, 0.0)), 1.0);
        assert_eq!(b.intensity_at(Vec2::new(4.0, 0.0)), 0.0);
    }

    #[test]
    fn square_shape_uses_chebyshev_distance() {
        let b = TerrainBrush {
            radius: 4.0,
            falloff: BrushFalloff::Constant,
            strength: 1.0,
            shape: BrushShape::Square,
        };
        // Corner of the bounding box; Euclidean distance ~5.7 (outside
        // a circle) but Chebyshev distance 4.0 (on the square's edge,
        // which is exclusive).
        assert_eq!(b.intensity_at(Vec2::new(4.0, 4.0)), 0.0);
        // Inside the square, outside the inscribed circle.
        assert_eq!(b.intensity_at(Vec2::new(3.0, 3.0)), 1.0);
    }

    #[test]
    fn non_positive_radius_returns_zero() {
        let z = brush_intensity(0.0, &BrushFalloff::Constant, BrushShape::Circle, Vec2::ZERO);
        assert_eq!(z, 0.0);
        let z = brush_intensity(
            -1.0,
            &BrushFalloff::Constant,
            BrushShape::Circle,
            Vec2::ZERO,
        );
        assert_eq!(z, 0.0);
        let z = brush_intensity(
            f32::NAN,
            &BrushFalloff::Constant,
            BrushShape::Circle,
            Vec2::ZERO,
        );
        assert_eq!(z, 0.0);
        let z = brush_intensity(
            f32::INFINITY,
            &BrushFalloff::Constant,
            BrushShape::Circle,
            Vec2::ZERO,
        );
        assert_eq!(z, 0.0);
    }

    #[test]
    fn non_finite_offset_returns_zero() {
        let i = brush_intensity(
            1.0,
            &BrushFalloff::Constant,
            BrushShape::Circle,
            Vec2::new(f32::NAN, 0.0),
        );
        assert_eq!(i, 0.0);
    }

    // -----------------------------------------------------------------
    // Custom falloff
    // -----------------------------------------------------------------

    #[test]
    fn custom_falloff_interpolates_between_samples() {
        let f = BrushFalloff::try_custom(&[(0.0, 1.0), (1.0, 0.0)]).unwrap();
        assert!((f.evaluate(0.0) - 1.0).abs() < 1e-5);
        assert!((f.evaluate(0.5) - 0.5).abs() < 1e-5);
        assert!((f.evaluate(1.0) - 0.0).abs() < 1e-5);
    }

    #[test]
    fn custom_falloff_clamps_out_of_range() {
        let f = BrushFalloff::try_custom(&[(0.2, 0.9), (0.8, 0.1)]).unwrap();
        // Below first sample: clamps to first sample's intensity.
        assert_eq!(f.evaluate(-1.0), 0.9);
        assert_eq!(f.evaluate(0.0), 0.9);
        // Above last sample: clamps to last sample's intensity.
        assert_eq!(f.evaluate(0.95), 0.1);
        assert_eq!(f.evaluate(2.0), 0.1);
    }

    #[test]
    fn custom_falloff_handles_duplicate_distances() {
        // Two samples at the same distance — must not divide by zero.
        let f = BrushFalloff::try_custom(&[(0.5, 1.0), (0.5, 0.0)]).unwrap();
        let v = f.evaluate(0.5);
        // Either endpoint is acceptable; ensure it's finite and in [0, 1].
        assert!(v.is_finite());
        assert!((0.0..=1.0).contains(&v));
    }

    #[test]
    fn custom_falloff_empty_input_errors() {
        let err = BrushFalloff::try_custom(&[]).unwrap_err();
        assert_eq!(err, CustomFalloffError::Empty);
    }

    #[test]
    fn custom_falloff_too_many_samples_errors() {
        let big = vec![(0.5, 0.5); MAX_CUSTOM_FALLOFF_SAMPLES + 1];
        let err = BrushFalloff::try_custom(&big).unwrap_err();
        assert!(matches!(
            err,
            CustomFalloffError::TooManySamples {
                got,
                max
            } if got == MAX_CUSTOM_FALLOFF_SAMPLES + 1 && max == MAX_CUSTOM_FALLOFF_SAMPLES
        ));
    }

    #[test]
    fn custom_falloff_non_finite_sample_errors() {
        let err = BrushFalloff::try_custom(&[(0.0, 1.0), (f32::NAN, 0.0)]).unwrap_err();
        assert_eq!(err, CustomFalloffError::NonFiniteSample { index: 1 });
    }

    #[test]
    fn custom_falloff_unsorted_distance_errors() {
        let err = BrushFalloff::try_custom(&[(0.5, 1.0), (0.2, 0.0)]).unwrap_err();
        assert_eq!(err, CustomFalloffError::UnsortedDistance { index: 1 });
    }

    // -----------------------------------------------------------------
    // Property: intensity is always in [0, 1] (Phase Gate adjacent —
    // sculpt/paint tools rely on this to keep their effects bounded.)
    // -----------------------------------------------------------------

    mod properties {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn intensity_stays_in_unit_interval(
                radius in 0.001f32..1_000.0,
                offset_x in -2_000.0f32..2_000.0,
                offset_y in -2_000.0f32..2_000.0,
                falloff_idx in 0u8..3,
            ) {
                let falloff = match falloff_idx {
                    0 => BrushFalloff::Linear,
                    1 => BrushFalloff::Smooth,
                    _ => BrushFalloff::Constant,
                };
                let i_circle = brush_intensity(
                    radius,
                    &falloff,
                    BrushShape::Circle,
                    Vec2::new(offset_x, offset_y),
                );
                let i_square = brush_intensity(
                    radius,
                    &falloff,
                    BrushShape::Square,
                    Vec2::new(offset_x, offset_y),
                );
                prop_assert!((0.0..=1.0).contains(&i_circle), "circle: {i_circle}");
                prop_assert!((0.0..=1.0).contains(&i_square), "square: {i_square}");
            }
        }
    }
}

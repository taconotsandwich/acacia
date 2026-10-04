//! Property: the LOD screen-space size formula is monotone.
//!
//! For any fixed bounding-sphere radius and FOV, projected screen coverage
//! decreases strictly as entity distance increases. Quantified by:
//!
//!     `lod_screen_size(d1) > lod_screen_size(d2)` whenever `d1 < d2`
//!
//! The pure function under test is `acacia_render3d::lod_screen_size`. There
//! is already a hand-written monotone test in `crates/acacia-render3d/src/tests/lod/math.rs`;
//! this file adds the `proptest`-based property exercise the spec asks for.

use acacia_render3d::lod_screen_size;
use proptest::prelude::*;

proptest! {
    /// Strict-monotone-decreasing property: any two strictly-ordered positive
    /// distances must produce strictly-ordered screen sizes (in reverse).
    ///
    /// Radii and distances are kept bounded so the `tan(fov/2)` and float
    /// reciprocal stay in well-conditioned ranges (no underflow / Inf).
    #[test]
    fn lod_screen_size_strict_monotone_decreasing(
        radius in 0.01f32..1_000.0,
        d1 in 0.01f32..10_000.0,
        delta in 0.001f32..10_000.0,
        fov_deg in 5.0f32..170.0,
        viewport in 16.0f32..8192.0,
    ) {
        let fov_y = fov_deg.to_radians();
        let d2 = d1 + delta;

        let s1 = lod_screen_size(radius, d1, fov_y, viewport);
        let s2 = lod_screen_size(radius, d2, fov_y, viewport);

        prop_assert!(
            s1 > s2,
            "expected s1 > s2 but got s1 = {s1}, s2 = {s2} \
             (radius = {radius}, d1 = {d1}, d2 = {d2}, fov = {fov_deg} deg, viewport = {viewport})"
        );
    }

    /// All outputs in the positive-distance domain are finite and positive.
    #[test]
    fn lod_screen_size_positive_and_finite(
        radius in 0.01f32..1_000.0,
        distance in 0.01f32..10_000.0,
        fov_deg in 5.0f32..170.0,
        viewport in 16.0f32..8192.0,
    ) {
        let fov_y = fov_deg.to_radians();
        let size = lod_screen_size(radius, distance, fov_y, viewport);
        prop_assert!(size.is_finite(), "size is not finite: {size}");
        prop_assert!(size > 0.0, "size is not positive: {size}");
    }

    /// Scaling radius scales the result linearly. This is implied by the
    /// formula `radius / (distance * tan(fov/2)) * viewport`.
    #[test]
    fn lod_screen_size_linear_in_radius(
        r1 in 0.01f32..100.0,
        scale in 1.01f32..50.0,
        distance in 1.0f32..1_000.0,
        fov_deg in 30.0f32..120.0,
        viewport in 256.0f32..4096.0,
    ) {
        let fov_y = fov_deg.to_radians();
        let r2 = r1 * scale;
        let s1 = lod_screen_size(r1, distance, fov_y, viewport);
        let s2 = lod_screen_size(r2, distance, fov_y, viewport);
        let ratio = s2 / s1;
        prop_assert!(
            (ratio - scale).abs() / scale < 1e-4,
            "expected linear scaling: ratio = {ratio} but scale = {scale}"
        );
    }
}

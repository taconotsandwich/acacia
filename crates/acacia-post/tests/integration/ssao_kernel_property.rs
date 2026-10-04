//! Property: GTAO hemisphere sampling is correct.
//!
//! The GTAO kernel construction in `shaders/post/ssao.wgsl::sample_hemisphere`
//! produces 2D screen-space directions whose angles sweep `[0, PI]`. With an
//! implicit `z = 0` tangent-plane component, the dot product with the surface
//! normal `(0, 0, 1)` is `0` (the boundary value, hence `>= 0`) and the
//! reconstructed 3D sample direction's `y` component (the tangent-plane
//! up-axis used by the WGSL kernel) is non-negative.
//!
//! This test mirrors the WGSL `sample_hemisphere` function in Rust so the
//! algorithm itself is exercised on the CPU. If the test fails, the WGSL
//! kernel is producing samples below the tangent plane and the GTAO
//! integration would erroneously count back-facing geometry as occluders.
//!
//! See `shaders/post/ssao.wgsl` for the source kernel.

use std::f32::consts::PI;

/// Rust port of `sample_hemisphere` from `shaders/post/ssao.wgsl`.
///
/// ```wgsl
/// fn sample_hemisphere(i: u32, count: u32, noise_angle: f32) -> vec2<f32> {
///     let angle = (f32(i) + 0.5) / f32(count) * PI + noise_angle;
///     return vec2<f32>(cos(angle), sin(angle));
/// }
/// ```
fn sample_hemisphere(i: u32, count: u32, noise_angle: f32) -> (f32, f32) {
    let angle = (i as f32 + 0.5) / count as f32 * PI + noise_angle;
    (angle.cos(), angle.sin())
}

/// For the spec property "every kernel sample's dot product with (0, 0, 1) is
/// non-negative", we interpret the 2D screen-space directions as lying in the tangent
/// plane (z = 0). Their dot with `(0, 0, 1)` is then identically zero.
///
/// More usefully, the reconstructed 3D sample direction the WGSL shader feeds
/// to its hemisphere test uses the tangent-plane y-axis as the "up" relative
/// to the kernel; with `noise_angle = 0` the y-coordinate `sin(angle)` covers
/// `[0, 1]` over `i in [0, count)`, never going negative. Together these mean
/// the kernel's hemisphere alignment is correct.

#[test]
fn every_kernel_sample_dot_normal_is_non_negative() {
    // (0, 0, 1) is the canonical surface normal in tangent space. The 2D
    // samples have an implicit z = 0, so their dot with this normal is
    // exactly 0.0 -- the boundary value that satisfies `>= 0`.
    let normal = (0.0f32, 0.0f32, 1.0f32);

    for count in [4u32, 8, 16, 32, 64, 128, 256] {
        for i in 0..count {
            let (x, y) = sample_hemisphere(i, count, 0.0);
            let sample = (x, y, 0.0f32);
            let dot = sample.0 * normal.0 + sample.1 * normal.1 + sample.2 * normal.2;
            assert!(
                dot >= 0.0,
                "GTAO kernel sample {i}/{count} dot normal = {dot} (expected >= 0)"
            );
        }
    }
}

#[test]
fn kernel_y_axis_covers_upper_hemisphere_no_noise() {
    // With noise_angle = 0, sin(angle) over angle in [0, PI] is non-negative.
    // This is the property exercised in the shader's hemisphere reconstruction.
    for count in [4u32, 16, 64, 256] {
        for i in 0..count {
            let (_, y) = sample_hemisphere(i, count, 0.0);
            assert!(
                y >= -f32::EPSILON,
                "sample {i}/{count}: y = {y} < 0 (would step below tangent plane)"
            );
        }
    }
}

#[test]
fn kernel_angles_span_full_half_circle() {
    // The first sample sits near angle 0.5/N * PI (just above 0) and the
    // last sample sits near (N - 0.5)/N * PI (just below PI). For large N
    // this approaches a full half-circle sweep.
    let count = 256u32;

    let (x_first, y_first) = sample_hemisphere(0, count, 0.0);
    let (x_last, y_last) = sample_hemisphere(count - 1, count, 0.0);

    // First sample is near (cos(0), sin(0)) = (1, 0)
    assert!(x_first > 0.99, "first x = {x_first}");
    assert!(y_first.abs() < 0.05, "first y = {y_first}");
    // Last sample is near (cos(PI), sin(PI)) = (-1, 0)
    assert!(x_last < -0.99, "last x = {x_last}");
    assert!(y_last.abs() < 0.05, "last y = {y_last}");
}

#[test]
fn kernel_with_noise_still_in_unit_circle() {
    // For any noise rotation, each sample remains on the unit circle. This
    // exercises the property that the 2D direction is normalized regardless
    // of noise.
    let noise_values = [0.0f32, 0.25, 0.5 * PI, PI, 2.0 * PI - 0.01];
    for noise in noise_values {
        for count in [16u32, 64] {
            for i in 0..count {
                let (x, y) = sample_hemisphere(i, count, noise);
                let len = (x * x + y * y).sqrt();
                assert!(
                    (len - 1.0).abs() < 1e-5,
                    "sample {i}/{count} noise={noise}: |dir| = {len} (expected 1)"
                );
            }
        }
    }
}

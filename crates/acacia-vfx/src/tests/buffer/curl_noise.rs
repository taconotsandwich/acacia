//! The curl noise behind the `Noise` modifier: a bounded, divergence-free
//! flow field whose octaves double in frequency and halve in amplitude.

use acacia_core::engine::ToGlam;
use acacia_core::{Vector2, Vector3};

use crate::buffer::ParticleVec;

/// The step of the central differences these checks take: the curl's own,
/// so a discrete divergence lands on the same noise samples and cancels.
const STEP: f32 = 1.0e-3;

/// The steepest slope of one octave of value noise. Lattice values lie in
/// `[-1, 1)`, so neighbours differ by less than 2, and the quintic fade
/// `6t^5 - 15t^4 + 10t^3` rises at most 15/8 per unit; a central difference
/// is a mean of the slope, so it never exceeds it either.
const MAX_SLOPE: f32 = 2.0 * 15.0 / 8.0;

/// Slack for rounding in the differences.
const TOLERANCE: f32 = 1.0e-2;

/// Points every `1e-4` along a slanted line, finer than the difference step
/// on every axis, so the line samples both sides of each lattice boundary
/// it crosses.
fn line<V: Copy>(origin: V, direction: V, at: impl Fn(V, V, f32) -> V) -> impl Iterator<Item = V> {
    (0..30_000).map(move |index| at(origin, direction, index as f32 * 1.0e-4))
}

fn line2() -> impl Iterator<Item = Vector2> {
    line(Vector2::new(-0.37, 0.21), Vector2::new(0.83, 0.56), |o, d, t| o + d * t)
}

fn line3() -> impl Iterator<Item = Vector3> {
    line(
        Vector3::new(0.13, -0.42, 0.29),
        Vector3::new(0.71, 0.53, 0.46),
        |o, d, t| o + d * t,
    )
}

#[test]
fn one_octave_stays_within_the_noise_slope_across_lattice_cells() {
    for point in line2() {
        let curl = Vector2::curl_noise(point, 1);
        assert!(
            curl.abs().to_glam().max_element() <= MAX_SLOPE + TOLERANCE,
            "2D curl at {point:?} is {curl:?}"
        );
    }
    // Each 3D component is the difference of two such slopes.
    for point in line3() {
        let curl = Vector3::curl_noise(point, 1);
        assert!(
            curl.abs().to_glam().max_element() <= 2.0 * MAX_SLOPE + TOLERANCE,
            "3D curl at {point:?} is {curl:?}"
        );
    }
}

#[test]
fn the_flow_is_divergence_free() {
    let x2 = Vector2::new(STEP, 0.0);
    let y2 = Vector2::new(0.0, STEP);
    for point in line2().step_by(500) {
        let divergence = (Vector2::curl_noise(point + x2, 3).x - Vector2::curl_noise(point - x2, 3).x
            + Vector2::curl_noise(point + y2, 3).y
            - Vector2::curl_noise(point - y2, 3).y)
            / (2.0 * STEP);
        assert!(divergence.abs() < 0.05, "2D divergence at {point:?} is {divergence}");
    }
    let axes = [Vector3::UNIT_X * STEP, Vector3::UNIT_Y * STEP, Vector3::UNIT_Z * STEP];
    for point in line3().step_by(500) {
        let divergence = (0..3)
            .map(|axis| {
                (Vector3::curl_noise(point + axes[axis], 3) - Vector3::curl_noise(point - axes[axis], 3)).to_array()
                    [axis]
            })
            .sum::<f32>()
            / (2.0 * STEP);
        assert!(divergence.abs() < 0.05, "3D divergence at {point:?} is {divergence}");
    }
}

#[test]
fn each_octave_doubles_the_frequency_and_halves_the_amplitude() {
    for point in line2().step_by(1000) {
        // Two octaves sum the base field and the field at twice the frequency
        // and half the amplitude, normalized by the total amplitude 1.5. The
        // slope of the second octave doubles with its frequency, which the
        // halved amplitude cancels.
        let expected = (Vector2::curl_noise(point, 1) + Vector2::curl_noise(point * 2.0, 1)) / 1.5;
        let two = Vector2::curl_noise(point, 2);
        assert!(
            (two - expected).abs().to_glam().max_element() < TOLERANCE,
            "at {point:?}: {two:?}, expected {expected:?}"
        );
        // Octaves are clamped to at least one.
        assert_eq!(Vector2::curl_noise(point, 0), Vector2::curl_noise(point, 1));
    }
}

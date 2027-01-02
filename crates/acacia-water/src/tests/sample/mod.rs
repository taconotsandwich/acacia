use std::f32::consts::TAU;

use glam::Vec2;

use super::*;
use crate::fft::Complex;
use crate::field::CascadeModes;

fn open_sea() -> WaveSpectrum {
    WaveSpectrum::new(10.0, Vec2::new(1.0, 0.3), 100_000.0)
}

/// The height of the drawn surface over `position`: every cascade, at the
/// render resolution, with the search run until it settles.
fn drawn_height(frame: &WaveFrame, rest_height: f32, position: Vec2) -> f32 {
    let mut rest = position;
    for _ in 0..64 {
        let offset = frame.displacement(rest);
        rest = position - Vec2::new(offset.x, offset.z);
    }
    rest_height + frame.displacement(rest).y
}

/// A surface holding one wave `amplitude` cos(k x) along x, k the grid step
/// `u` of a `patch_size` m tile, without choppiness.
fn single_wave(patch_size: f32, u: usize, amplitude: f32) -> SurfaceWaves {
    let size = 16;
    let mut amplitudes = vec![Complex::ZERO; size * size];
    amplitudes[u] = Complex::new(amplitude / 2.0, 0.0);
    let field = WaveField::from_modes(vec![CascadeModes { patch_size, amplitudes }], 0.0, size);
    SurfaceWaves {
        frame: OnceLock::new(),
        field,
        time: 0.0,
        model_error: 0.0,
        normal_step: 0.5 * patch_size / size as f32,
    }
}

#[test]
fn a_calm_surface_rests_flat_at_its_height() {
    let waves = SurfaceWaves::new(&WaveSpectrum::new(0.0, Vec2::X, 1.0), 1.0, 4);
    for position in [Vec2::ZERO, Vec2::new(31.0, -7.5), Vec2::new(-1.0e5, 2.0e4)] {
        let sample = waves.sample(12.0, position.to_script());
        assert_eq!(sample.height, 12.0);
        assert_eq!(sample.normal, Vector3::UNIT_Y);
        assert!(sample.error_bound < 1.0e-3, "{}", sample.error_bound);
    }
}

#[test]
fn the_sample_finds_the_water_the_waves_carry_over_a_point() {
    let mut waves = SurfaceWaves::new(&open_sea(), 1.0, 9);
    waves.advance_to(6.0);
    let mut moved = 0.0f32;
    for step in 0..64 {
        let rest = Vec2::new(step as f32 * 3.7 - 110.0, step as f32 * -2.9 + 40.0);
        let offset = waves.frame().displacement(rest);
        let carried_to = rest + Vec2::new(offset.x, offset.z);
        moved = moved.max(offset.x.abs().max(offset.z.abs()));

        let sample = waves.sample(-3.0, carried_to.to_script());
        let expected = -3.0 + offset.y;
        assert!(
            (sample.height - expected).abs() < 2.0e-3,
            "rest {rest}: {} against {expected}",
            sample.height
        );
        assert!(sample.error_bound - waves.model_error() < 1.0e-3);
    }
    assert!(moved > 0.2, "the waves should carry water sideways, by {moved} m");
}

#[test]
fn the_bound_covers_the_drawn_surface() {
    let spectrum = open_sea();
    let (choppiness, seed, time) = (1.0, 21, 7.5);
    let mut waves = SurfaceWaves::new(&spectrum, choppiness, seed);
    waves.advance_to(time);
    let drawn = WaveField::with_resolution(&spectrum, &OCEAN_CASCADES, choppiness, seed, 256).evaluate(time);

    let side = 32;
    let mut covered = 0;
    let mut worst = 0.0f32;
    for z in 0..side {
        for x in 0..side {
            let position = Vec2::new(x as f32 * 6.1 - 90.0, z as f32 * 5.3 + 40.0);
            let sample = waves.sample(2.0, position.to_script());
            let miss = (sample.height - drawn_height(&drawn, 2.0, position)).abs();
            worst = worst.max(miss / sample.error_bound);
            if miss <= sample.error_bound {
                covered += 1;
            }
        }
    }
    let share = covered as f32 / (side * side) as f32;
    assert!(
        share >= 0.99,
        "the bound holds for {share} of the points, worst {worst} bounds"
    );

    // The bound must stay tight enough to be worth reporting.
    let significant = 4.0 * spectrum.height_variance(0.0, f32::INFINITY).sqrt();
    assert!(
        waves.model_error() < 0.25 * significant,
        "{} m against a significant height of {significant} m",
        waves.model_error()
    );
}

#[test]
fn the_same_seed_and_time_give_the_same_sample_and_time_moves_it() {
    let mut first = SurfaceWaves::new(&open_sea(), 1.0, 5);
    let mut second = SurfaceWaves::new(&open_sea(), 1.0, 5);
    first.advance_to(3.25);
    second.advance_to(3.25);
    let position = Vec2::new(17.0, -42.0);
    let (a, b) = (
        first.sample(0.0, position.to_script()),
        second.sample(0.0, position.to_script()),
    );
    assert_eq!(a.height.to_bits(), b.height.to_bits());
    assert_eq!(
        a.normal.to_array().map(f32::to_bits),
        b.normal.to_array().map(f32::to_bits)
    );
    assert_eq!(a.error_bound.to_bits(), b.error_bound.to_bits());

    second.advance_to(4.25);
    assert_eq!(second.time(), 4.25);
    assert_ne!(second.sample(0.0, position.to_script()).height, a.height);
}

/// Skipping the steps nobody asks about changes no answer, and a moment is
/// evaluated by its first sample alone.
#[test]
fn waves_are_evaluated_only_when_a_sample_asks_for_their_moment() {
    let mut asked_every_step = SurfaceWaves::new(&open_sea(), 1.0, 5);
    let mut asked_once = asked_every_step.clone();
    let position = Vector2::new(17.0, -42.0);
    for step in 1..=5 {
        let time = f64::from(step) * 0.02;
        asked_every_step.advance_to(time);
        asked_every_step.sample(0.0, position);
        asked_once.advance_to(time);
        assert!(asked_once.frame.get().is_none(), "step {step}");
    }
    assert_eq!(asked_once.sample(0.0, position), asked_every_step.sample(0.0, position));

    asked_once.advance_to(asked_every_step.time());
    assert!(asked_once.frame.get().is_some(), "the same moment keeps its surface");
}

#[test]
fn the_normal_leans_away_from_the_rising_surface() {
    let (patch_size, u, amplitude) = (32.0, 2, 0.5);
    let waves = single_wave(patch_size, u, amplitude);
    let k = TAU * u as f32 / patch_size;
    // Midway between grid points, where the slope the grid holds is exact
    // to within the chord of its cell.
    for cell in [1, 3, 6, 10] {
        let x = (cell as f32 + 0.5) * patch_size / 16.0;
        let normal = waves.sample(0.0, Vector2::new(x, 4.0)).normal;
        let rise = -amplitude * k * (k * x).sin();
        let leaned = -normal.x / normal.y;
        assert!((normal.length() - 1.0).abs() < 1.0e-5);
        assert!(normal.z.abs() < 1.0e-6, "{normal}");
        assert!(
            (leaned - rise).abs() < 0.05 * amplitude * k,
            "x {x}: {leaned} against {rise}"
        );
    }
}

#[test]
fn error_bound_adds_inversion_miss_times_surface_slope() {
    let (patch_size, u, amplitude, choppiness) = (32.0, 2, 2.4, 0.9);
    let size = 16;
    let mut amplitudes = vec![Complex::ZERO; size * size];
    amplitudes[u] = Complex::new(amplitude / 2.0, 0.0);
    let field = WaveField::from_modes(vec![CascadeModes { patch_size, amplitudes }], choppiness, size);
    let waves = SurfaceWaves {
        frame: OnceLock::new(),
        field,
        time: 0.0,
        model_error: 0.0,
        normal_step: 0.5 * patch_size / size as f32,
    };

    let position = Vec2::new(6.8, 4.0);
    let sample = waves.sample(0.0, position.to_script());
    assert!(sample.normal.y >= 0.5 && sample.normal.y < 0.99, "{}", sample.normal);
    let rest = rest_position(waves.frame(), position);
    let offset = waves.frame().displacement(rest);
    let miss = (Vec2::new(rest.x + offset.x, rest.y + offset.z) - position).length();
    assert!(miss > 1.0e-2, "expected a nonzero inversion miss, got {miss}");
    let expected = miss * (1.0 - sample.normal.y.powi(2)).sqrt() / sample.normal.y;
    assert!(
        (sample.error_bound - expected).abs() < 1.0e-5,
        "bound {} against expected {expected}",
        sample.error_bound
    );
}

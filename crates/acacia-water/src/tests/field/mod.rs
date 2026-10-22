use std::f32::consts::TAU;

use glam::{Vec2, Vec3};

use super::*;
use crate::cascade::{WaveCascade, OCEAN_CASCADES, PHYSICAL_CASCADE_COUNT};

fn open_sea() -> WaveSpectrum {
    WaveSpectrum::new(10.0, Vec2::new(1.0, 0.3), 100_000.0)
}

fn physical() -> &'static [WaveCascade] {
    &OCEAN_CASCADES[..PHYSICAL_CASCADE_COUNT]
}

fn grid_height_variance(frame: &WaveFrame) -> f64 {
    let size = frame.resolution();
    let mut sum = 0.0f64;
    for z in 0..size {
        for x in 0..size {
            let height: f32 = (0..frame.cascade_count())
                .map(|cascade| frame.grid_point(cascade, x, z).y)
                .sum();
            sum += f64::from(height) * f64::from(height);
        }
    }
    sum / (size * size) as f64
}

/// A field holding one travelling wave of amplitude `amplitude` m along
/// grid step `(u, v)` of a `patch_size` m tile.
fn single_wave(patch_size: f32, u: usize, v: usize, amplitude: f32, choppiness: f32) -> WaveField {
    let size = 16;
    let mut amplitudes = vec![Complex::ZERO; size * size];
    // A height of amplitude `a` cos(k.x - w t) is `a / 2` on the mode and
    // nothing on its mirror: the mirror term adds the conjugate.
    amplitudes[v * size + u] = Complex::new(amplitude / 2.0, 0.0);
    WaveField::from_modes(
        vec![CascadeModes {
            patch_size,
            amplitudes,
        }],
        choppiness,
        size,
    )
}

#[test]
fn the_same_seed_gives_the_same_surface_bit_for_bit() {
    let first = WaveField::new(&open_sea(), physical(), 1.0, 7).evaluate(12.5);
    let second = WaveField::new(&open_sea(), physical(), 1.0, 7).evaluate(12.5);
    let other = WaveField::new(&open_sea(), physical(), 1.0, 8).evaluate(12.5);

    let size = first.resolution();
    let mut differs = false;
    for cascade in 0..first.cascade_count() {
        for z in 0..size {
            for x in 0..size {
                let a = first.grid_point(cascade, x, z);
                let b = second.grid_point(cascade, x, z);
                assert_eq!(
                    a.to_array().map(f32::to_bits),
                    b.to_array().map(f32::to_bits)
                );
                differs |= a != other.grid_point(cascade, x, z);
            }
        }
    }
    assert!(differs, "another seed should draw another sea");
}

#[test]
fn the_grid_holds_exactly_the_variance_of_its_modes() {
    let field = WaveField::new(&open_sea(), physical(), 1.0, 3);
    // Parseval: the mean square height over the tile is the sum of the
    // squared magnitudes of its height spectrum.
    for time in [0.0, 4.0, 9.5] {
        let frame = field.evaluate(time);
        let size = field.resolution();
        let mut vertical = vec![Complex::ZERO; size * size];
        let mut lateral = vec![Complex::ZERO; size * size];
        let mut expected = 0.0f64;
        let mut actual = 0.0f64;
        for (cascade, modes) in field.cascades.iter().enumerate() {
            spectra_at(modes, size, time, &mut vertical, &mut lateral);
            for (index, value) in vertical.iter().enumerate() {
                // vertical = h + i dx; recover h from it and its mirror.
                let (u, v) = (index % size, index / size);
                let mirror = vertical[((size - v) % size) * size + (size - u) % size];
                let height = (*value + mirror.conj()).scale(0.5);
                expected += f64::from(height.re).powi(2) + f64::from(height.im).powi(2);
            }
            for z in 0..size {
                for x in 0..size {
                    actual += f64::from(frame.grid_point(cascade, x, z).y).powi(2);
                }
            }
        }
        actual /= (size * size) as f64;
        assert!(
            (actual - expected).abs() < 1e-4 * expected,
            "{actual} against {expected}"
        );
    }
}

#[test]
fn the_surface_carries_the_spectrum_variance_of_its_bands() {
    let spectrum = open_sea();
    let band = spectrum.height_variance(0.0, physical()[PHYSICAL_CASCADE_COUNT - 1].max_wavenumber);
    let seeds = 32;
    let mean: f64 = (0..seeds)
        .map(|seed| {
            grid_height_variance(&WaveField::new(&spectrum, physical(), 1.0, seed).evaluate(0.0))
        })
        .sum::<f64>()
        / seeds as f64;
    let mean = mean as f32;
    // The grid samples the spectrum at discrete wave vectors, so it matches
    // the integral only to within the sampling of its peak.
    assert!((mean - band).abs() < 0.2 * band, "{mean} against {band}");
}

#[test]
fn a_single_wave_travels_at_its_phase_speed() {
    let patch_size = 32.0;
    let field = single_wave(patch_size, 2, 0, 0.5, 0.0);
    let k = TAU * 2.0 / patch_size;
    let omega = deep_water_frequency(k);
    for time in [0.0f32, 1.0, 2.5] {
        let frame = field.evaluate(f64::from(time));
        for step in 0..16 {
            let x = step as f32 * 2.0;
            let expected = 0.5 * (k * x - omega * time).cos();
            let height = frame.displacement(Vec2::new(x, 5.0)).y;
            assert!(
                (height - expected).abs() < 1e-5,
                "x {x} t {time}: {height} against {expected}"
            );
        }
    }
}

#[test]
fn choppiness_pulls_points_towards_the_crests() {
    let patch_size = 32.0;
    let field = single_wave(patch_size, 0, 2, 0.5, 1.0);
    let frame = field.evaluate(0.0);
    // Height 0.5 cos(k z); the crest sits at z = 0, so the point a quarter
    // wave before it moves forward and the one after it moves back.
    let quarter = patch_size / 8.0;
    let before = frame.displacement(Vec2::new(3.0, -quarter));
    let after = frame.displacement(Vec2::new(3.0, quarter));
    assert!((before.z - 0.5).abs() < 1e-5, "{before}");
    assert!((after.z + 0.5).abs() < 1e-5, "{after}");
    assert!(before.x.abs() < 1e-6 && after.x.abs() < 1e-6);
    let crest = frame.displacement(Vec2::new(3.0, 0.0));
    assert!(
        crest.z.abs() < 1e-5 && (crest.y - 0.5).abs() < 1e-5,
        "{crest}"
    );
}

#[test]
fn sampling_at_a_grid_point_returns_that_point_and_wraps_with_the_tile() {
    let field = WaveField::new(&open_sea(), &OCEAN_CASCADES[..1], 1.0, 11);
    let frame = field.evaluate(3.0);
    let patch_size = OCEAN_CASCADES[0].patch_size;
    let spacing = patch_size / frame.resolution() as f32;
    for (x, z) in [(0, 0), (5, 9), (63, 1)] {
        let at = Vec2::new(x as f32 * spacing, z as f32 * spacing);
        let expected = frame.grid_point(0, x, z);
        assert!((frame.displacement(at) - expected).abs().max_element() < 1e-5);
        let shifted = at + Vec2::new(-3.0 * patch_size, 1_000.0 * patch_size);
        assert!((frame.displacement(shifted) - expected).abs().max_element() < 1e-3);
    }
    let between = frame.displacement(Vec2::splat(spacing * 0.5));
    let corners = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, z)| frame.grid_point(0, x, z));
    let mean = corners.iter().copied().sum::<Vec3>() / 4.0;
    assert!((between - mean).abs().max_element() < 1e-5);
}

#[test]
fn a_finer_grid_repeats_the_coarse_grid_waves() {
    let spectrum = open_sea();
    let coarse = WaveField::with_resolution(&spectrum, physical(), 1.0, 5, 64);
    let fine = WaveField::with_resolution(&spectrum, physical(), 1.0, 5, 128);
    for (coarse, fine) in coarse.cascades.iter().zip(&fine.cascades) {
        for v in 0..64 {
            for u in 0..64 {
                let (su, sv) = (signed(u, 64), signed(v, 64));
                let wrap = |s: i32| s.rem_euclid(128) as usize;
                let fine_mode = fine.amplitudes[wrap(sv) * 128 + wrap(su)];
                let coarse_mode = coarse.amplitudes[v * 64 + u];
                if coarse_mode != Complex::ZERO {
                    assert_eq!(coarse_mode, fine_mode, "mode ({su}, {sv})");
                }
            }
        }
    }
    // Both grids carry the same waves, so where their points coincide the
    // surfaces agree.
    let (coarse, fine) = (coarse.evaluate(2.0), fine.evaluate(2.0));
    for cascade in 0..coarse.cascade_count() {
        for (x, z) in [(0, 0), (7, 30), (63, 12)] {
            let (a, b) = (
                coarse.grid_point(cascade, x, z),
                fine.grid_point(cascade, 2 * x, 2 * z),
            );
            assert!((a - b).abs().max_element() < 1e-4, "{a} against {b}");
        }
    }
}

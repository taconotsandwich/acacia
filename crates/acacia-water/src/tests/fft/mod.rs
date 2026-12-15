use std::f64::consts::TAU;

use super::*;

/// The transform written out as its double sum, in f64.
fn direct_inverse(grid: &[Complex], size: usize) -> Vec<(f64, f64)> {
    let mut out = vec![(0.0, 0.0); size * size];
    for y in 0..size {
        for x in 0..size {
            let (mut re, mut im) = (0.0, 0.0);
            for v in 0..size {
                for u in 0..size {
                    let value = grid[v * size + u];
                    let angle = TAU * ((u * x + v * y) % size) as f64 / size as f64;
                    let (sin, cos) = angle.sin_cos();
                    re += f64::from(value.re) * cos - f64::from(value.im) * sin;
                    im += f64::from(value.re) * sin + f64::from(value.im) * cos;
                }
            }
            out[y * size + x] = (re, im);
        }
    }
    out
}

#[test]
fn the_fast_transform_matches_the_direct_sum() {
    let size = 8;
    let grid: Vec<Complex> = (0..size * size)
        .map(|index| {
            let t = index as f32;
            Complex::new((t * 0.37).sin(), (t * 1.13).cos() * 0.5)
        })
        .collect();
    let expected = direct_inverse(&grid, size);

    let mut transformed = grid.clone();
    InverseFft2::new(size).run(&mut transformed);

    for (actual, (re, im)) in transformed.iter().zip(expected) {
        assert!((f64::from(actual.re) - re).abs() < 1e-4, "{actual:?} against {re}");
        assert!((f64::from(actual.im) - im).abs() < 1e-4, "{actual:?} against {im}");
    }
}

#[test]
fn a_single_bin_becomes_a_plane_wave() {
    let size = 16;
    let mut grid = vec![Complex::ZERO; size * size];
    grid[3 * size + 2] = Complex::new(1.0, 0.0);

    InverseFft2::new(size).run(&mut grid);

    for y in 0..size {
        for x in 0..size {
            let angle = TAU * ((2 * x + 3 * y) % size) as f64 / size as f64;
            let value = grid[y * size + x];
            assert!((f64::from(value.re) - angle.cos()).abs() < 1e-5);
            assert!((f64::from(value.im) - angle.sin()).abs() < 1e-5);
        }
    }
}

#[test]
#[should_panic(expected = "not a power of two")]
fn sizes_must_be_powers_of_two() {
    InverseFft2::new(12);
}

#[test]
fn times_i_rotates_by_a_quarter_turn() {
    let value = Complex::new(2.0, 3.0);
    assert_eq!(value.times_i(), Complex::new(-3.0, 2.0));
    assert_eq!(value.times_i(), Complex::new(0.0, 1.0) * value);
    assert_eq!(value.times_i().times_i(), Complex::new(-2.0, -3.0));
}

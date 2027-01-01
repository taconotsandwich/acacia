//! Seeded CPU value noise and its fractional Brownian motion.

use crate::{Vector2, Vector3};

/// Deterministic CPU value noise: an integer-hash lattice of values in
/// `[-1, 1)`, blended with Perlin's quintic fade, and fractional Brownian
/// motion (summed octaves) over it.
///
/// Every function is a pure function of its point and seed, gives the same
/// bits on every platform and in C# (`Acacia.Engine.Mathematics.Noise`), and
/// stays in `[-1, 1)` for finite input. Seed 0 is the field the particle curl
/// noise of `acacia-vfx` samples.
pub struct Noise;

// The octave counts fBm sums: at least one, and no more than float detail can show.
const MIN_OCTAVES: u32 = 1;
const MAX_OCTAVES: u32 = 8;

impl Noise {
    /// One octave of 2D value noise at `point`, in `[-1, 1)`.
    pub fn value_2d(point: Vector2, seed: u32) -> f32 {
        let floor = Vector2::new(libm::floorf(point.x), libm::floorf(point.y));
        let [ix, iy] = [floor.x as i32, floor.y as i32];
        let u = fade(point.x - floor.x);
        let v = fade(point.y - floor.y);
        let c00 = lattice_2d(ix, iy, seed);
        let c10 = lattice_2d(ix.wrapping_add(1), iy, seed);
        let c01 = lattice_2d(ix, iy.wrapping_add(1), seed);
        let c11 = lattice_2d(ix.wrapping_add(1), iy.wrapping_add(1), seed);
        lerp(lerp(c00, c10, u), lerp(c01, c11, u), v)
    }

    /// One octave of 3D value noise at `point`, in `[-1, 1)`.
    pub fn value_3d(point: Vector3, seed: u32) -> f32 {
        let floor = Vector3::new(libm::floorf(point.x), libm::floorf(point.y), libm::floorf(point.z));
        let [ix, iy, iz] = [floor.x as i32, floor.y as i32, floor.z as i32];
        let [jx, jy, jz] = [ix.wrapping_add(1), iy.wrapping_add(1), iz.wrapping_add(1)];
        let u = fade(point.x - floor.x);
        let v = fade(point.y - floor.y);
        let w = fade(point.z - floor.z);
        let x00 = lerp(lattice_3d(ix, iy, iz, seed), lattice_3d(jx, iy, iz, seed), u);
        let x10 = lerp(lattice_3d(ix, jy, iz, seed), lattice_3d(jx, jy, iz, seed), u);
        let x01 = lerp(lattice_3d(ix, iy, jz, seed), lattice_3d(jx, iy, jz, seed), u);
        let x11 = lerp(lattice_3d(ix, jy, jz, seed), lattice_3d(jx, jy, jz, seed), u);
        lerp(lerp(x00, x10, v), lerp(x01, x11, v), w)
    }

    /// Fractional Brownian motion of 2D value noise: `octaves` octaves, each at
    /// twice the frequency and half the amplitude of the last, normalized by
    /// the total amplitude so the sum stays in `[-1, 1)`. `octaves` is clamped
    /// to `1..=8`.
    pub fn fbm_2d(point: Vector2, octaves: u32, seed: u32) -> f32 {
        fbm(octaves, |frequency| Self::value_2d(point * frequency, seed))
    }

    /// Fractional Brownian motion of 3D value noise, as [`Noise::fbm_2d`].
    pub fn fbm_3d(point: Vector3, octaves: u32, seed: u32) -> f32 {
        fbm(octaves, |frequency| Self::value_3d(point * frequency, seed))
    }
}

fn fbm(octaves: u32, mut octave: impl FnMut(f32) -> f32) -> f32 {
    let octaves = octaves.clamp(MIN_OCTAVES, MAX_OCTAVES);
    let mut frequency = 1.0_f32;
    let mut amplitude = 1.0_f32;
    let mut sum = 0.0_f32;
    let mut total = 0.0_f32;
    for _ in 0..octaves {
        sum += octave(frequency) * amplitude;
        total += amplitude;
        frequency *= 2.0;
        amplitude *= 0.5;
    }
    sum / total
}

// A 32-bit avalanche finalizer mapping a lattice key to well-mixed bits.
fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

// The top 24 bits of a hash, mapped to `[-1, 1)`.
fn signed_unit(bits: u32) -> f32 {
    (bits >> 8) as f32 * (1.0 / (1u32 << 24) as f32) * 2.0 - 1.0
}

fn lattice_2d(ix: i32, iy: i32, seed: u32) -> f32 {
    signed_unit(hash(
        (ix as u32).wrapping_mul(0x8da6_b343) ^ (iy as u32).wrapping_mul(0xd816_3841) ^ seed,
    ))
}

fn lattice_3d(ix: i32, iy: i32, iz: i32, seed: u32) -> f32 {
    signed_unit(hash(
        (ix as u32).wrapping_mul(0x8da6_b343)
            ^ (iy as u32).wrapping_mul(0xd816_3841)
            ^ (iz as u32).wrapping_mul(0xcb1a_b31f)
            ^ seed,
    ))
}

// Perlin's quintic fade `6t^5 - 15t^4 + 10t^3`: zero first and second
// derivatives at the lattice, so the field is C2 continuous.
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
#[path = "tests/noise.rs"]
mod tests;

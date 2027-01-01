//! A seeded pseudo-random generator on SplitMix64.

use serde::{Deserialize, Serialize};

use crate::random::{SPLITMIX64_GAMMA, split_mix64, unit_f32_from_u32};

use crate::{Quaternion, Vector2, Vector3};

/// A seeded pseudo-random generator: a SplitMix64 stream with ranges, unit
/// circle and sphere points and rotations drawn from it.
///
/// The same seed gives the same sequence on every platform and in C#
/// (`Acacia.Engine.Mathematics.SeededRandom`), bit for bit, so networked prediction
/// and replays can draw from it. Every float is built from the top 24 bits of
/// a draw, and the circle, sphere and rotation draws use rejection sampling
/// and a square root, never trigonometry, so both languages round alike.
/// Not for cryptography.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SeededRandom {
    state: u64,
}

impl SeededRandom {
    /// A generator whose sequence starts from `seed`.
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// The generator's state; a generator set to it repeats the sequence from here.
    pub const fn state(&self) -> u64 {
        self.state
    }

    /// Restores a state read with [`SeededRandom::state`].
    pub fn set_state(&mut self, state: u64) {
        self.state = state;
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        let value = split_mix64(self.state);
        self.state = self.state.wrapping_add(SPLITMIX64_GAMMA);
        value
    }

    /// The next 32 random bits: the high half of [`SeededRandom::next_u64`].
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    /// A float in `[0, 1)` with 24 random bits.
    pub fn value(&mut self) -> f32 {
        unit_f32_from_u32(self.next_u32())
    }

    /// A float in `[min, max)`: `min + (max - min) * value()`.
    pub fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.value()
    }

    /// An integer in `[min, max)`; `min` when `max <= min`.
    pub fn range_int(&mut self, min: i32, max: i32) -> i32 {
        if max <= min {
            return min;
        }
        let span = (i64::from(max) - i64::from(min)) as u64;
        let offset = (u64::from(self.next_u32()) * span) >> 32;
        (i64::from(min) + offset as i64) as i32
    }

    /// A point inside the unit circle, uniformly distributed.
    pub fn inside_unit_circle(&mut self) -> Vector2 {
        loop {
            let point = Vector2::new(self.signed_unit(), self.signed_unit());
            if point.x * point.x + point.y * point.y <= 1.0 {
                return point;
            }
        }
    }

    /// A point on the unit circle, uniformly distributed.
    pub fn on_unit_circle(&mut self) -> Vector2 {
        loop {
            let point = Vector2::new(self.signed_unit(), self.signed_unit());
            let length_squared = point.x * point.x + point.y * point.y;
            if length_squared > 0.0 && length_squared <= 1.0 {
                let length = libm::sqrtf(length_squared);
                return Vector2::new(point.x / length, point.y / length);
            }
        }
    }

    /// A point inside the unit sphere, uniformly distributed.
    pub fn inside_unit_sphere(&mut self) -> Vector3 {
        loop {
            let point = Vector3::new(self.signed_unit(), self.signed_unit(), self.signed_unit());
            if point.x * point.x + point.y * point.y + point.z * point.z <= 1.0 {
                return point;
            }
        }
    }

    /// A point on the unit sphere, uniformly distributed.
    pub fn on_unit_sphere(&mut self) -> Vector3 {
        loop {
            let point = Vector3::new(self.signed_unit(), self.signed_unit(), self.signed_unit());
            let length_squared = point.x * point.x + point.y * point.y + point.z * point.z;
            if length_squared > 0.0 && length_squared <= 1.0 {
                let length = libm::sqrtf(length_squared);
                return Vector3::new(point.x / length, point.y / length, point.z / length);
            }
        }
    }

    /// A unit rotation, uniformly distributed over all orientations.
    pub fn rotation(&mut self) -> Quaternion {
        loop {
            let [x, y, z, w] = [
                self.signed_unit(),
                self.signed_unit(),
                self.signed_unit(),
                self.signed_unit(),
            ];
            let length_squared = x * x + y * y + z * z + w * w;
            if length_squared > 0.0 && length_squared <= 1.0 {
                let length = libm::sqrtf(length_squared);
                return Quaternion::new(x / length, y / length, z / length, w / length);
            }
        }
    }

    // A float in `[-1, 1)`; exact, since `value()` is a multiple of 2^-24.
    fn signed_unit(&mut self) -> f32 {
        self.range(-1.0, 1.0)
    }
}

#[cfg(test)]
#[path = "tests/seeded_random.rs"]
mod tests;

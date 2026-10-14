//! Counter-based random numbers shared by the CPU and GPU backends.
//!
//! Every random draw a particle makes is a pure function of its own 32-bit
//! seed and a fixed *channel* (a salt naming what the draw is for):
//! `rand_unit(hash_u32(seed ^ channel))`. Nothing is sequential, so the draws
//! do not depend on the order the simulation asks for them, a modifier can be
//! moved without reshuffling every other value, and the GPU kernels (which
//! port [`hash_u32`] and [`rand_unit`] from `particle_common.wgsl`) produce the
//! same numbers from the same seed and channel.
//!
//! A particle's seed comes from the emitter seed and the particle's *spawn
//! index* (how many particles the emitter had spawned before it), so the same
//! emitter seed replays the same particles however the frames are sliced.

use glam::{Vec2, Vec3};

/// 32-bit avalanche finalizer: turns a counter into a well-mixed `u32`.
///
/// Must stay bit-identical to `hash_u32` in `shaders/vfx/particle_common.wgsl`.
#[inline]
pub(crate) const fn hash_u32(x: u32) -> u32 {
    let mut x = x;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

/// Map a `u32` to a float in `[0, 1)` from its top 24 bits.
///
/// Must stay bit-identical to `rand_unit` in `particle_common.wgsl`.
#[inline]
pub(crate) fn rand_unit(x: u32) -> f32 {
    (x >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// Collapse a 64-bit emitter seed to the 32 bits the hash consumes.
#[inline]
pub(crate) const fn fold_seed(seed: u64) -> u32 {
    (seed as u32) ^ ((seed >> 32) as u32)
}

/// The seed of the particle an emitter spawns `spawn_index`-th.
///
/// The golden-ratio multiply spreads consecutive indices across the word
/// before the hash, exactly as the GPU spawn kernel does with its thread index.
#[inline]
pub(crate) const fn particle_seed(emitter_seed: u32, spawn_index: u32) -> u32 {
    hash_u32(emitter_seed ^ spawn_index.wrapping_mul(0x9e37_79b9))
}

/// A seed for emitter-level draws (a rate range, a burst's count or
/// probability) keyed by what is being decided and when.
#[inline]
pub(crate) const fn event_seed(emitter_seed: u32, key: u32, counter: u32) -> u32 {
    hash_u32(emitter_seed ^ hash_u32(key ^ hash_u32(counter)))
}

/// The random source of one particle (or one emitter-level event).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ParticleRandom(u32);

impl ParticleRandom {
    /// Wrap a seed produced by [`particle_seed`] or [`event_seed`].
    #[inline]
    pub(crate) const fn new(seed: u32) -> Self {
        Self(seed)
    }

    /// The seed itself (stored per particle so later draws stay stable).
    #[inline]
    pub(crate) const fn seed(self) -> u32 {
        self.0
    }

    /// The raw hashed bits for `channel`.
    #[inline]
    pub(crate) const fn bits(self, channel: u32) -> u32 {
        hash_u32(self.0 ^ channel)
    }

    /// A uniform draw in `[0, 1)` for `channel`.
    #[inline]
    pub(crate) fn unit(self, channel: u32) -> f32 {
        rand_unit(self.bits(channel))
    }

    /// A uniform draw in `[lo, hi)` for `channel` (`hi < lo` is allowed).
    #[inline]
    pub(crate) fn range(self, channel: u32, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit(channel)
    }

    /// A point on the unit sphere: `z` uniform in `[-1, 1]`, azimuth uniform.
    /// Matches `hashed_unit_sphere` in the GPU spawn kernel.
    #[inline]
    pub(crate) fn unit_sphere(self, channel_z: u32, channel_azimuth: u32) -> Vec3 {
        let z = self.unit(channel_z) * 2.0 - 1.0;
        let angle = self.unit(channel_azimuth) * std::f32::consts::TAU;
        let r = (1.0 - z * z).max(0.0).sqrt();
        Vec3::new(r * angle.cos(), r * angle.sin(), z)
    }

    /// A point on the unit circle.
    #[inline]
    pub(crate) fn unit_circle(self, channel: u32) -> Vec2 {
        let angle = self.unit(channel) * std::f32::consts::TAU;
        Vec2::new(angle.cos(), angle.sin())
    }
}

/// The fixed channels every backend draws from. Values below `0x100` belong
/// to the emitter shapes and must match the salts in `particle_spawn.wgsl`.
pub(crate) mod channel {
    /// Initial speed.
    pub(crate) const SPEED: u32 = 0x1234;
    /// Initial lifetime.
    pub(crate) const LIFETIME: u32 = 0x5678;
    /// Initial size (one channel per component for per-component ranges).
    pub(crate) const SIZE: u32 = 0x2000;
    /// Initial rotation.
    pub(crate) const ROTATION: u32 = 0x2100;
    /// Initial angular velocity.
    pub(crate) const ANGULAR_VELOCITY: u32 = 0x2200;
    /// Initial color (four channels: one per component).
    pub(crate) const COLOR: u32 = 0x2300;
    /// Shape-option direction randomization (two channels).
    pub(crate) const RANDOMIZE_DIRECTION: u32 = 0x3000;
    /// Shape shell/volume selection (one channel).
    pub(crate) const EMIT_FROM: u32 = 0x3200;
    /// First modifier channel; modifier `i` owns
    /// `MODIFIER + i * MODIFIER_STRIDE ..` (one channel per component).
    pub(crate) const MODIFIER: u32 = 0x4000;
    /// Channels reserved per modifier.
    pub(crate) const MODIFIER_STRIDE: u32 = 0x10;
    /// Emitter-level draw keys (combined with a counter by `event_seed`):
    /// the rate over time uses `RATE`, the rate over distance `RATE + 1`.
    pub(crate) const RATE: u32 = 0x5000;
    /// The start delay drawn each time playback starts.
    pub(crate) const START_DELAY: u32 = 0x5800;
    /// Burst probability and count keys: burst `i` uses `BURST + i * 2` and
    /// `BURST + i * 2 + 1`.
    pub(crate) const BURST: u32 = 0x6000;
    /// Sub-emitter releases: entry `i` uses `SUB_EMITTER + i`.
    pub(crate) const SUB_EMITTER: u32 = 0x7000;
    /// A trail's width along its ribbon.
    pub(crate) const TRAIL_WIDTH: u32 = 0x7800;

    /// The channel base of modifier `index`.
    #[inline]
    pub(crate) const fn modifier(index: usize) -> u32 {
        MODIFIER.wrapping_add((index as u32).wrapping_mul(MODIFIER_STRIDE))
    }
}

#[cfg(test)]
#[path = "tests/random/mod.rs"]
mod tests;

//! When particles are born: a continuous rate, a rate per distance travelled,
//! and scheduled bursts.

use serde::{Deserialize, Serialize};

use crate::value::ParticleValue;

fn default_rate() -> ParticleValue<f32> {
    ParticleValue::Constant(10.0)
}

fn zero() -> ParticleValue<f32> {
    ParticleValue::Constant(0.0)
}

/// What spawns particles over time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct EmissionConfig {
    /// Particles per second, sampled at the cycle progress.
    #[serde(default = "default_rate")]
    pub rate_over_time: ParticleValue<f32>,
    /// Particles per world unit the emitter travels, sampled at the cycle
    /// progress.
    #[serde(default = "zero")]
    pub rate_over_distance: ParticleValue<f32>,
    /// Scheduled bursts on top of the rates.
    pub bursts: Vec<Burst>,
}

impl Default for EmissionConfig {
    fn default() -> Self {
        Self {
            rate_over_time: default_rate(),
            rate_over_distance: zero(),
            bursts: Vec::new(),
        }
    }
}

fn one_cycle() -> u32 {
    1
}

fn certain() -> f32 {
    1.0
}

/// A scheduled burst of particles.
///
/// Fires at `time`, then every `interval` seconds, `cycles` times in all
/// (`0` repeats for as long as the emitter emits). Times are measured from the
/// start of the emitter's cycle, so a looping emitter repeats its bursts every
/// cycle. Each fire happens with `probability` and releases `count` particles
/// (rounded to the nearest whole number), both drawn per fire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Burst {
    /// Seconds into the cycle of the first fire.
    #[serde(default)]
    pub time: f32,
    /// Particles released per fire.
    pub count: ParticleValue<f32>,
    /// Total fires; `0` repeats forever.
    #[serde(default = "one_cycle")]
    pub cycles: u32,
    /// Seconds between fires.
    #[serde(default)]
    pub interval: f32,
    /// Chance in `[0, 1]` that each fire happens.
    #[serde(default = "certain")]
    pub probability: f32,
}

impl Burst {
    /// A single burst of `count` particles at `time`.
    pub fn once(time: f32, count: u32) -> Self {
        Self {
            time,
            count: ParticleValue::Constant(count as f32),
            cycles: 1,
            interval: 0.0,
            probability: 1.0,
        }
    }

    /// A burst of `count` particles at `time`, repeated `cycles` times in all
    /// every `interval` seconds (`cycles == 0` repeats forever).
    pub fn repeating(time: f32, count: u32, cycles: u32, interval: f32) -> Self {
        Self {
            cycles,
            interval,
            ..Self::once(time, count)
        }
    }
}

impl Default for Burst {
    fn default() -> Self {
        Self::once(0.0, 0)
    }
}

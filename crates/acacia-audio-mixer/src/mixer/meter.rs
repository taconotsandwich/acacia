use super::effect_meter::EffectMeter;
use crate::dsp::chain::MAX_EFFECTS;
use acacia_audio_core::MAX_AUDIO_CHANNELS;
use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BusMeterSnapshot {
    pub channels: u32,
    #[serde(with = "channel_levels")]
    pub peak: [f32; MAX_AUDIO_CHANNELS],
    #[serde(with = "channel_levels")]
    pub rms: [f32; MAX_AUDIO_CHANNELS],
}

mod channel_levels {
    use acacia_audio_core::MAX_AUDIO_CHANNELS;
    use serde::{Deserialize, Serialize};

    pub fn serialize<S: serde::Serializer>(
        levels: &[f32; MAX_AUDIO_CHANNELS],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        if levels.iter().any(|value| !value.is_finite()) {
            return Err(serde::ser::Error::custom("non-finite meter level"));
        }
        levels.as_slice().serialize(serializer)
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<[f32; MAX_AUDIO_CHANNELS], D::Error> {
        Vec::<f32>::deserialize(deserializer)?
            .try_into()
            .map_err(|_| serde::de::Error::custom("meter must have 64 channel slots"))
    }
}

impl Default for BusMeterSnapshot {
    fn default() -> Self {
        Self {
            channels: 0,
            peak: [0.0; MAX_AUDIO_CHANNELS],
            rms: [0.0; MAX_AUDIO_CHANNELS],
        }
    }
}

impl BusMeterSnapshot {
    pub fn peak_level(&self) -> f32 {
        self.peak[..(self.channels as usize).min(MAX_AUDIO_CHANNELS)]
            .iter()
            .copied()
            .fold(0.0, f32::max)
    }

    pub fn rms_level(&self) -> f32 {
        (self.rms[..(self.channels as usize).min(MAX_AUDIO_CHANNELS)]
            .iter()
            .map(|value| value.powi(2))
            .sum::<f32>()
            / (self.channels as usize).clamp(1, MAX_AUDIO_CHANNELS) as f32)
            .sqrt()
    }
}

#[derive(Debug)]
pub struct BusMeter {
    #[cfg(feature = "test-support")]
    pub exclusive_cost: acacia_audio_effects::cost::CostMeter,
    #[cfg(not(feature = "test-support"))]
    pub(crate) exclusive_cost: acacia_audio_effects::cost::CostMeter,
    #[cfg(feature = "test-support")]
    pub inclusive_cost: acacia_audio_effects::cost::CostMeter,
    #[cfg(not(feature = "test-support"))]
    pub(crate) inclusive_cost: acacia_audio_effects::cost::CostMeter,
    channels: AtomicU32,
    peak: [AtomicU32; MAX_AUDIO_CHANNELS],
    rms: [AtomicU32; MAX_AUDIO_CHANNELS],
    #[cfg(feature = "test-support")]
    /// What each effect slot of the bus costs, written where the chain runs.
    pub effects: [EffectMeter; MAX_EFFECTS],
    #[cfg(not(feature = "test-support"))]
    /// What each effect slot of the bus costs, written where the chain runs.
    pub(crate) effects: [EffectMeter; MAX_EFFECTS],
    /// The bus's HDR window, written where the window moves.
    pub(crate) hdr: super::graph::hdr::HdrMeter,
    _storage: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl Default for BusMeter {
    fn default() -> Self {
        Self {
            exclusive_cost: Default::default(),
            inclusive_cost: Default::default(),
            channels: AtomicU32::new(0),
            peak: std::array::from_fn(|_| AtomicU32::new(0)),
            rms: std::array::from_fn(|_| AtomicU32::new(0)),
            effects: std::array::from_fn(|_| EffectMeter::default()),
            hdr: Default::default(),
            _storage: None,
        }
    }
}

impl BusMeter {
    pub fn read(&self) -> BusMeterSnapshot {
        BusMeterSnapshot {
            channels: self.channels.load(Ordering::Relaxed),
            peak: std::array::from_fn(|i| f32::from_bits(self.peak[i].load(Ordering::Relaxed))),
            rms: std::array::from_fn(|i| f32::from_bits(self.rms[i].load(Ordering::Relaxed))),
        }
    }
    test_access! {

        pub(crate) fn update(&self, samples: &[f32], channels: usize, sample_rate: u32) {
            let frames = samples.len() / channels;
            let decay = 10.0_f32.powf(-12.0 * frames as f32 / sample_rate as f32 / 20.0);
            for channel in 0..channels.min(MAX_AUDIO_CHANNELS) {
                let mut peak = f32::from_bits(self.peak[channel].load(Ordering::Relaxed)) * decay;
                let mut squares = 0.0_f64;
                for frame in samples.chunks_exact(channels) {
                    let value = frame[channel].abs();
                    peak = peak.max(value);
                    squares += f64::from(value).powi(2);
                }
                let rms = (squares / frames.max(1) as f64).sqrt() as f32;
                self.peak[channel].store(peak.to_bits(), Ordering::Relaxed);
                self.rms[channel].store(rms.to_bits(), Ordering::Relaxed);
            }
            for channel in channels.min(MAX_AUDIO_CHANNELS)..MAX_AUDIO_CHANNELS {
                self.peak[channel].store(0, Ordering::Relaxed);
                self.rms[channel].store(0, Ordering::Relaxed);
            }
            self.channels
                .store(channels.min(MAX_AUDIO_CHANNELS) as u32, Ordering::Relaxed);
        }
    }

    test_access! {

        pub(crate) fn reset(&self) {
            self.exclusive_cost.reset();
            self.inclusive_cost.reset();
            self.hdr.reset();
            for value in self.peak.iter().chain(&self.rms) {
                value.store(0, Ordering::Relaxed);
            }
        }
    }

    /// Start every slot's cost again, for a bus whose effects were rebuilt.
    pub(crate) fn reset_effect_meters(&self) {
        self.exclusive_cost.reset();
        self.inclusive_cost.reset();
        for cost in &self.effects {
            cost.reset();
        }
    }
}

#[cfg(test)]
#[path = "../tests/mixer/meter/mod.rs"]
mod tests;
pub trait BusMeterInternal: Sized {
    fn new(
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<std::sync::Arc<Self>, acacia_audio_core::AudioError>;

    fn exclusive_cost(&self) -> &acacia_audio_effects::cost::CostMeter;
    fn inclusive_cost(&self) -> &acacia_audio_effects::cost::CostMeter;
    fn effects(&self) -> &[EffectMeter; MAX_EFFECTS];
    fn hdr(&self) -> &super::graph::hdr::HdrMeter;
}

impl BusMeterInternal for BusMeter {
    fn new(
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<std::sync::Arc<Self>, acacia_audio_core::AudioError> {
        let storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            acacia_audio_core::memory::arc_storage_bytes::<Self>() as u64,
        )?;
        Ok(std::sync::Arc::new(Self {
            _storage: Some(storage),
            ..Self::default()
        }))
    }

    fn exclusive_cost(&self) -> &acacia_audio_effects::cost::CostMeter {
        &self.exclusive_cost
    }
    fn inclusive_cost(&self) -> &acacia_audio_effects::cost::CostMeter {
        &self.inclusive_cost
    }
    fn effects(&self) -> &[EffectMeter; MAX_EFFECTS] {
        &self.effects
    }
    fn hdr(&self) -> &super::graph::hdr::HdrMeter {
        &self.hdr
    }
}

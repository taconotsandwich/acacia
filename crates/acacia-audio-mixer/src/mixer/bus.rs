use super::graph::meter::BusMeter;
use crate::dsp::chain::EffectChain;
use crate::mixer::graph::meter::BusMeterInternal;
use acacia_audio_analysis::{AnalyzerSlots, empty_slots};

use acacia_audio_capture_api::FadeState;

use acacia_audio_core::BusId;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::buffer::DspBuffer;
use std::sync::Arc;

#[derive(Debug)]
pub struct Bus {
    #[cfg(feature = "test-support")]
    pub sidechain_levels: super::sidechain::SidechainHistory,
    #[cfg(not(feature = "test-support"))]
    pub(crate) sidechain_levels: super::sidechain::SidechainHistory,
    pub id: BusId,
    pub name: String,
    pub parent: Option<BusId>,
    pub children: DspBuffer<BusId>,
    pub volume: f32,
    #[cfg(feature = "test-support")]
    pub fade: FadeState,
    #[cfg(not(feature = "test-support"))]
    pub(crate) fade: FadeState,
    #[cfg(feature = "test-support")]
    pub gain_automation: acacia_audio_clock::AutomationCurve,
    #[cfg(not(feature = "test-support"))]
    pub(crate) gain_automation: acacia_audio_clock::AutomationCurve,
    #[cfg(feature = "test-support")]
    pub snapshot: super::snapshot_ramp::SnapshotMix,
    #[cfg(not(feature = "test-support"))]
    pub(crate) snapshot: super::snapshot_ramp::SnapshotMix,
    #[cfg(feature = "test-support")]
    pub modulators: acacia_audio_voice::voice::effect_modulation::Modulators,
    #[cfg(not(feature = "test-support"))]
    pub(crate) modulators: acacia_audio_voice::voice::effect_modulation::Modulators,
    #[cfg(feature = "test-support")]
    pub effects: EffectChain,
    #[cfg(not(feature = "test-support"))]
    pub(crate) effects: EffectChain,
    #[cfg(feature = "test-support")]
    pub analyzers: AnalyzerSlots,
    #[cfg(not(feature = "test-support"))]
    pub(crate) analyzers: AnalyzerSlots,
    pub meter: Arc<BusMeter>,
    #[cfg(feature = "test-support")]
    pub duck_gain: f32,
    #[cfg(not(feature = "test-support"))]
    pub(crate) duck_gain: f32,
    pub muted: bool,
    pub soloed: bool,
    pub paused: bool,
    pub mix_buffer: DspBuffer<f32>,
    _name_storage: acacia_audio_core::memory::MemoryReservation,
}

impl Bus {
    pub fn new(
        id: BusId,
        name: &str,
        parent: Option<BusId>,
        buffer_size: usize,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let mix_buffer = DspBuffer::filled(buffer_size, 0.0, memory)?;
        let name_storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            name.len() as u64,
        )?;
        let meter = BusMeter::new(memory)?;
        Ok(Self {
            sidechain_levels: Default::default(),
            id,
            name: name.to_owned(),
            parent,
            children: DspBuffer::default(),
            volume: 1.0,
            fade: FadeState::new_instant(1.0),
            gain_automation: Default::default(),
            snapshot: Default::default(),
            modulators: [None; acacia_audio_voice::voice::modulation::MAX_MODULATORS],
            effects: EffectChain::default(),
            analyzers: empty_slots(),
            meter,
            duck_gain: 1.0,
            muted: false,
            soloed: false,
            paused: false,
            mix_buffer,
            _name_storage: name_storage,
        })
    }

    /// Let the meter and the analyzers see the finished block.
    pub(crate) fn observe(
        &mut self,
        samples: usize,
        channels: usize,
        rate: u32,
        start_sample: u64,
    ) {
        self.sidechain_levels
            .record(&self.mix_buffer[..samples], channels, start_sample);
        self.meter
            .update(&self.mix_buffer[..samples], channels, rate);
        for analyzer in self.analyzers.iter_mut().flatten() {
            analyzer.analyze(&self.mix_buffer[..samples], channels, rate, start_sample);
        }
    }

    /// Apply gain to the mix buffer in-place.
    pub fn apply_gain(&mut self, gain: f32) {
        for sample in self.mix_buffer.iter_mut() {
            *sample *= gain;
        }
    }

    /// Add samples from `source` into the mix buffer.
    pub fn mix_add(&mut self, source: &[f32]) {
        for (dst, src) in self.mix_buffer.iter_mut().zip(source.iter()) {
            *dst += *src;
        }
    }

    /// Zero-fill the mix buffer.
    pub fn clear_buffer(&mut self) {
        self.mix_buffer.fill(0.0);
    }
}

impl acacia_audio_voice::voice::sidechain::SidechainBus for Bus {
    fn id(&self) -> BusId {
        self.id
    }

    fn sidechain_level(&self, sample: u64) -> f32 {
        self.sidechain_levels.delayed(sample)
    }
}

#[cfg(test)]
#[path = "../tests/mixer/bus/mod.rs"]
mod tests;

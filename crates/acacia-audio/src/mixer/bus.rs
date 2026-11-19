use super::analysis::{AnalyzerSlots, empty_slots};
use super::meter::BusMeter;
use crate::BusId;
use crate::dsp::chain::EffectChain;
use crate::memory::buffer::DspBuffer;
use crate::voice::fade::FadeState;
use std::sync::Arc;

#[derive(Debug)]
pub struct Bus {
    pub(crate) sidechain_levels: super::sidechain::SidechainHistory,
    pub id: BusId,
    pub name: String,
    pub parent: Option<BusId>,
    pub children: DspBuffer<BusId>,
    pub volume: f32,
    pub(crate) fade: FadeState,
    pub(crate) gain_automation: crate::AutomationCurve,
    pub(crate) snapshot: super::snapshot_ramp::SnapshotMix,
    pub(crate) modulators: crate::voice::effect_modulation::Modulators,
    pub(crate) effects: EffectChain,
    pub(crate) analyzers: AnalyzerSlots,
    pub meter: Arc<BusMeter>,
    pub(crate) duck_gain: f32,
    pub muted: bool,
    pub soloed: bool,
    pub paused: bool,
    pub mix_buffer: DspBuffer<f32>,
    _name_storage: crate::memory::MemoryReservation,
}

impl Bus {
    pub fn new(
        id: BusId,
        name: &str,
        parent: Option<BusId>,
        buffer_size: usize,
        memory: &crate::AudioMemory,
    ) -> Result<Self, crate::AudioError> {
        let mix_buffer = DspBuffer::filled(buffer_size, 0.0, memory)?;
        let name_storage = memory.reserve(crate::AudioMemoryCategory::Dsp, name.len() as u64)?;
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
            modulators: [None; crate::MAX_MODULATORS],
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

#[cfg(test)]
#[path = "../tests/mixer/bus/mod.rs"]
mod tests;

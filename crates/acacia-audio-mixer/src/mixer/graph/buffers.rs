use super::hdr::HopTables;

use super::{BusGraph, EffectChain, ModulationBlock, RenderLimits, SidechainInputs};

use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, buffer::DspBuffer};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
test_access! {

pub(super) struct GraphScratch {
    pub(super) send_buffer: DspBuffer<f32>,
    pub(super) duck_gains: DspBuffer<f32>,
    pub(super) modulation: ModulationBlock,
    pub(super) modulation_inputs: SidechainInputs,
    memory: AudioMemory,
    _modulation_storage: MemoryReservation,
}
}

impl std::fmt::Debug for GraphScratch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GraphScratch")
            .field("send_buffer", &self.send_buffer)
            .field("duck_gains", &self.duck_gains)
            .field("modulation_storage", &self._modulation_storage)
            .finish_non_exhaustive()
    }
}

impl GraphScratch {
    pub(super) fn new(limits: RenderLimits, memory: &AudioMemory) -> Result<Self, AudioError> {
        let invalid = || AudioError::InvalidParameter {
            name: "graph buffers",
            reason: "capacity exceeds the addressable range",
        };
        let samples = limits
            .max_frames
            .checked_mul(limits.out_channels)
            .ok_or_else(invalid)?;
        samples
            .checked_mul(size_of::<f32>())
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or_else(invalid)?;
        let modulation_bytes = limits
            .max_frames
            .checked_mul(size_of::<
                [f32; acacia_audio_voice::voice::modulation::MAX_MODULATORS],
            >())
            .and_then(|bytes| bytes.checked_mul(2))
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or_else(invalid)?;
        let storage = memory.reserve(AudioMemoryCategory::Dsp, modulation_bytes as u64)?;
        let send_buffer = DspBuffer::filled(samples, 0.0, memory)?;
        let duck_gains = DspBuffer::filled(limits.max_frames, 1.0, memory)?;
        let mut modulation = ModulationBlock::default();
        modulation.reserve(limits.max_frames);
        let mut modulation_inputs = SidechainInputs::default();
        modulation_inputs.reserve(limits.max_frames);
        Ok(Self {
            send_buffer,
            duck_gains,
            modulation,
            modulation_inputs,
            memory: memory.clone(),
            _modulation_storage: storage,
        })
    }
}

#[derive(Debug, Default)]
struct BusPreparation {
    mix: DspBuffer<f32>,
    history: crate::mixer::sidechain::SidechainHistory,
    effects: EffectChain,
}
test_access! {

pub(crate) struct GraphPreparation {
    limits: RenderLimits,
    sample_rate: u32,
    scratch: GraphScratch,
    buses: DspBuffer<BusPreparation>,
    hdr: HopTables,
    vcas: DspBuffer<DspBuffer<f32>>,
}
}

impl BusGraph {
    test_access! {
        pub(crate) fn prepare_buffers(
            &self,
            limits: RenderLimits,
            sample_rate: u32,
        ) -> Result<Option<GraphPreparation>, AudioError> {
            if limits == self.limits && sample_rate == self.sample_rate {
                return Ok(None);
            }
            let memory = &self.scratch.memory;
            let scratch = GraphScratch::new(limits, memory)?;
            let buses = DspBuffer::try_from_fn(self.buses.len(), memory, |index| {
                let mix = DspBuffer::filled(limits.sample_capacity(), 0.0, memory)?;
                let mut history = crate::mixer::sidechain::SidechainHistory::default();
                history.prepare(limits.max_frames, limits.out_channels, memory)?;
                let config = if index == 0 {
                    &self.preparation.master.effects
                } else {
                    &self.preparation.buses[index - 1].effects
                };
                let mut effects = EffectChain::from_config(config, limits, sample_rate, memory)?;
                effects.sync_modulation(&self.buses[index].modulators);
                Ok(BusPreparation {
                    mix,
                    history,
                    effects,
                })
            })?;
            let hdr = HopTables::new(self.buses.len(), limits, memory)?;
            let vcas = DspBuffer::try_from_fn(self.vcas.len(), memory, |index| {
                DspBuffer::filled(limits.max_frames, self.vcas[index].volume, memory)
            })?;
            Ok(Some(GraphPreparation {
                limits,
                sample_rate,
                scratch,
                buses,
                hdr,
                vcas,
            }))
        }
    }

    pub(crate) fn install_buffers(&mut self, prepared: Option<GraphPreparation>) {
        let Some(mut prepared) = prepared else {
            return;
        };
        for (bus, next) in self.buses.iter_mut().zip(prepared.buses.iter_mut()) {
            bus.mix_buffer = std::mem::take(&mut next.mix);
            bus.sidechain_levels = std::mem::take(&mut next.history);
            bus.effects = std::mem::take(&mut next.effects);
            bus.meter.reset_effect_meters();
        }
        for (vca, gains) in self.vcas.iter_mut().zip(prepared.vcas.iter_mut()) {
            vca.gains = std::mem::take(gains);
        }
        self.hdr.install_tables(prepared.hdr);
        self.scratch = prepared.scratch;
        self.limits = prepared.limits;
        self.sample_rate = prepared.sample_rate;
        self.preparation.set_sample_rate(prepared.sample_rate);
    }
}

#[cfg(test)]
#[path = "../../tests/mixer/graph_memory.rs"]
mod tests;

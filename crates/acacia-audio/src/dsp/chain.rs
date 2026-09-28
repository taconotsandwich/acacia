use super::{DspEffect, DspEffectConfig};
use crate::mixer::RenderLimits;
use crate::mixer::cost::Stopwatch;
use crate::mixer::effect_meter::EffectMeter;
use std::fmt;

mod parameters;
pub use parameters::PreparedEffect;

pub const MAX_EFFECTS: usize = 8;

pub struct EffectChain {
    pub(crate) slots: [Option<PreparedEffect>; MAX_EFFECTS],
    pub(crate) bypass: [bool; MAX_EFFECTS],
}

impl fmt::Debug for EffectChain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(
                self.slots
                    .iter()
                    .map(|slot| slot.as_ref().map(|e| e.processor.name())),
            )
            .finish()
    }
}

impl Default for EffectChain {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
            bypass: [false; MAX_EFFECTS],
        }
    }
}

impl EffectChain {
    pub(crate) fn from_config(config: &[DspEffectConfig], limits: RenderLimits, rate: u32) -> Self {
        let mut chain = Self::default();
        for (slot, config) in chain.slots.iter_mut().zip(config) {
            *slot = Some(PreparedEffect::new(config.build(
                limits.max_frames,
                limits.out_channels,
                rate,
            )));
        }
        chain
    }

    /// Run every effect that is not bypassed and time each occupied slot
    /// into `costs`, so a bypassed effect records the nothing it cost.
    pub(crate) fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        rate: u32,
        meters: Option<&[EffectMeter; MAX_EFFECTS]>,
        modulation: Option<&crate::voice::effect_modulation::EffectModulationBlock>,
    ) {
        for (index, (slot, bypass)) in self.slots.iter_mut().zip(self.bypass).enumerate() {
            if let Some(effect) = slot {
                let stopwatch = Stopwatch::start();
                if !bypass {
                    effect.process(
                        buffer,
                        frames,
                        channels,
                        rate,
                        modulation.map(|block| (index, block)),
                    );
                }
                if let Some(meters) = meters {
                    meters[index].cost.record(stopwatch.elapsed());
                    meters[index].report_latency(if bypass {
                        0
                    } else {
                        effect.processor.latency_frames()
                    });
                }
            }
        }
        super::flush_non_finite(buffer);
    }

    pub(crate) fn latency_frames(&self) -> usize {
        self.slots
            .iter()
            .zip(self.bypass)
            .filter_map(|(slot, bypass)| {
                slot.as_ref()
                    .filter(|_| !bypass)
                    .map(|effect| effect.processor.latency_frames())
            })
            .fold(0usize, usize::saturating_add)
    }

    pub(crate) fn tail_frames(
        &self,
        modulators: &crate::voice::effect_modulation::Modulators,
    ) -> usize {
        self.slots
            .iter()
            .zip(self.bypass)
            .enumerate()
            .filter_map(|(slot, (effect, bypass))| {
                effect
                    .as_ref()
                    .filter(|_| !bypass)
                    .map(|effect| effect.tail_samples(slot, modulators))
            })
            .fold(0usize, usize::saturating_add)
    }

    pub(crate) fn reset(&mut self) {
        for effect in self.slots.iter_mut().flatten() {
            effect.processor.reset();
        }
    }

    pub(crate) fn sync_modulation(
        &mut self,
        modulators: &crate::voice::effect_modulation::Modulators,
    ) {
        for (slot, effect) in self.slots.iter_mut().enumerate() {
            if let Some(effect) = effect {
                effect.sync_modulation(slot, modulators);
            }
        }
    }

    pub(crate) fn set_param(&mut self, slot: usize, index: usize, value: crate::dsp::DspValue<'_>) {
        if let Some(effect) = self.slots.get_mut(slot).and_then(Option::as_mut) {
            effect.set_param(index, value);
        }
    }
}

impl fmt::Debug for dyn DspEffect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

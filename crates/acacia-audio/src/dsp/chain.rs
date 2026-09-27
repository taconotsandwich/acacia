use super::{DspEffect, DspEffectConfig};
use crate::mixer::RenderLimits;
use crate::mixer::cost::Stopwatch;
use crate::mixer::effect_meter::EffectMeter;
use std::fmt;

pub const MAX_EFFECTS: usize = 8;

pub struct EffectChain {
    pub(crate) slots: [Option<Box<dyn DspEffect>>; MAX_EFFECTS],
    pub(crate) bypass: [bool; MAX_EFFECTS],
}

impl fmt::Debug for EffectChain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(
                self.slots
                    .iter()
                    .map(|slot| slot.as_ref().map(|e| e.name())),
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
            *slot = Some(config.build(limits.max_frames, limits.out_channels, rate));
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
        modulation: Option<(
            &crate::voice::effect_modulation::EffectModulation,
            &crate::voice::effect_modulation::EffectModulationBlock,
        )>,
    ) {
        for (index, (slot, bypass)) in self.slots.iter_mut().zip(self.bypass).enumerate() {
            if let Some(effect) = slot {
                let stopwatch = Stopwatch::start();
                if !bypass {
                    let modulated = modulation.is_some_and(|(cache, block)| {
                        block.process(
                            effect.as_mut(),
                            index,
                            cache,
                            &mut buffer[..frames * channels],
                            channels,
                            rate,
                        )
                    });
                    if !modulated {
                        effect.process(buffer, frames, channels, rate);
                    }
                }
                if let Some(meters) = meters {
                    meters[index].cost.record(stopwatch.elapsed());
                    meters[index].report_latency(if bypass { 0 } else { effect.latency_frames() });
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
                    .map(|effect| effect.latency_frames())
            })
            .fold(0usize, usize::saturating_add)
    }

    pub(crate) fn tail_frames(&self) -> usize {
        self.slots
            .iter()
            .zip(self.bypass)
            .filter_map(|(effect, bypass)| {
                effect
                    .as_ref()
                    .filter(|_| !bypass)
                    .map(|effect| effect.tail_samples())
            })
            .fold(0usize, usize::saturating_add)
    }

    pub(crate) fn reset(&mut self) {
        for effect in self.slots.iter_mut().flatten() {
            effect.reset();
        }
    }
}

impl fmt::Debug for dyn DspEffect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

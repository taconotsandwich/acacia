use super::{DspEffect, DspEffectConfig};
use crate::mixer::RenderLimits;
use crate::mixer::cost::{CostMeter, Stopwatch};
use std::fmt;

pub const MAX_BUS_EFFECTS: usize = 8;

pub struct EffectChain {
    pub(crate) slots: [Option<Box<dyn DspEffect>>; MAX_BUS_EFFECTS],
    pub(crate) bypass: [bool; MAX_BUS_EFFECTS],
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
            bypass: [false; MAX_BUS_EFFECTS],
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
        costs: &[CostMeter; MAX_BUS_EFFECTS],
    ) {
        for ((slot, bypass), cost) in self.slots.iter_mut().zip(self.bypass).zip(costs) {
            if let Some(effect) = slot {
                let stopwatch = Stopwatch::start();
                if !bypass {
                    effect.process(buffer, frames, channels, rate);
                }
                cost.record(stopwatch.elapsed());
            }
        }
        super::flush_non_finite(buffer);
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

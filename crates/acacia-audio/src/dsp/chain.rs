use super::{DspEffect, DspEffectConfig};
use crate::mixer::RenderLimits;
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

    pub(crate) fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        rate: u32,
    ) {
        for (slot, bypass) in self.slots.iter_mut().zip(self.bypass) {
            if !bypass {
                if let Some(effect) = slot {
                    effect.process(buffer, frames, channels, rate);
                }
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

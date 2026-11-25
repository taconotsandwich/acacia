use crate::dsp::chain::preparation::PreparedEffectInternal;

use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_effects::{MAX_EFFECTS, dsp::DspEffect};

use acacia_audio_core::RenderLimits;

use acacia_audio_effects::cost::Stopwatch;

use acacia_audio_effects::cost::EffectMeter;
use std::fmt;

#[cfg(feature = "test-support")]
pub mod order;
#[cfg(not(feature = "test-support"))]
mod order;
pub use order::EffectOrder;
pub mod parameters;
pub use parameters::PreparedEffect;
pub mod preparation;
pub use preparation::{EffectImpulse, EffectPreparation};

test_access! {

#[derive(Clone, Copy)]
pub(crate) struct ProcessBlock {
    pub frames: usize,
    pub channels: usize,
    pub sample_rate: u32,
    pub dsp_sample: u64,
}
}

pub struct EffectChain {
    #[cfg(feature = "test-support")]
    pub order: EffectOrder,
    #[cfg(not(feature = "test-support"))]
    pub(crate) order: EffectOrder,
    #[cfg(feature = "test-support")]
    pub slots: [Option<PreparedEffect>; MAX_EFFECTS],
    #[cfg(not(feature = "test-support"))]
    pub(crate) slots: [Option<PreparedEffect>; MAX_EFFECTS],
    #[cfg(feature = "test-support")]
    pub bypass: [bool; MAX_EFFECTS],
    #[cfg(not(feature = "test-support"))]
    pub(crate) bypass: [bool; MAX_EFFECTS],
}

impl fmt::Debug for EffectChain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(
                self.order
                    .slots()
                    .iter()
                    .map(|&slot| self.slots[slot].as_ref().map(|e| e.processor.name())),
            )
            .finish()
    }
}

impl Default for EffectChain {
    fn default() -> Self {
        Self {
            order: EffectOrder::default(),
            slots: std::array::from_fn(|_| None),
            bypass: [false; MAX_EFFECTS],
        }
    }
}

impl EffectChain {
    test_access! {
        pub(crate) fn from_config(
            config: &[DspEffectConfig],
            limits: RenderLimits,
            rate: u32,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Self, acacia_audio_core::AudioError> {
            let mut chain = Self {
                order: EffectOrder::from_count(config.len()),
                ..Self::default()
            };
            for (slot, config) in chain.slots.iter_mut().zip(config) {
                *slot = Some(PreparedEffect::from_config(config, limits, rate, memory)?);
            }
            Ok(chain)
        }
    }

    /// Run every effect that is not bypassed and time each occupied slot
    /// into `costs`, so a bypassed effect records the nothing it cost.
    pub(crate) fn process<'a>(
        &mut self,
        buffer: &mut [f32],
        block: ProcessBlock,
        meters: Option<&[EffectMeter; MAX_EFFECTS]>,
        modulation: Option<&acacia_audio_voice::voice::modulation::block::ModulationBlock>,
        sidechains: impl Fn(acacia_audio_core::BusId) -> Option<acacia_audio_effects::DspSidechain<'a>>,
        mut compensation: Option<crate::mixer::compensation::ChainCompensation<'_>>,
    ) {
        for &index in self.order.slots() {
            let bypass = self.bypass[index];
            if let Some(effect) = &mut self.slots[index] {
                let window = meters.map_or(0, |meters| meters[index].cost.window());
                let stopwatch = Stopwatch::start();
                if !bypass {
                    if let Some(compensation) = &mut compensation {
                        let samples = block
                            .frames
                            .saturating_mul(block.channels)
                            .min(buffer.len());
                        compensation.delay(index, &mut buffer[..samples]);
                    }
                    let sidechain = compensation
                        .as_ref()
                        .and_then(|value| value.input(index))
                        .or_else(|| effect.processor.sidechain().and_then(&sidechains));
                    effect.process(
                        buffer,
                        block,
                        modulation.map(|modulation| (index, modulation)),
                        sidechain,
                    );
                }
                if let Some(meters) = meters {
                    meters[index].cost.record(window, stopwatch.elapsed());
                    meters[index].report_latency(if bypass {
                        0
                    } else {
                        effect.processor.latency_frames()
                    });
                }
            }
        }
        acacia_audio_effects::dsp::flush_non_finite(buffer);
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
        modulators: &acacia_audio_voice::voice::effect_modulation::Modulators,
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
    test_access! {

        pub(crate) fn reset(&mut self) {
            for effect in self.slots.iter_mut().flatten() {
                effect.processor.reset();
            }
        }
    }

    pub(crate) fn disable_automation(&mut self) {
        for effect in self.slots.iter_mut().flatten() {
            effect.disable_automation();
        }
    }

    pub(crate) fn retire_modulators(
        &self,
        slot: usize,
        next: Option<&PreparedEffect>,
        modulators: &mut acacia_audio_voice::voice::effect_modulation::Modulators,
    ) {
        if let Some(previous) = &self.slots[slot]
            && next.is_none_or(|next| !next.preserves_identity_of(previous))
        {
            acacia_audio_voice::voice::effect_modulation::retire_effect(
                modulators,
                slot,
                previous.processor.kind(),
                |value| value.target(),
            );
        }
    }
    test_access! {

        pub(crate) fn sync_modulation(
            &mut self,
            modulators: &acacia_audio_voice::voice::effect_modulation::Modulators,
        ) {
            for (slot, effect) in self.slots.iter_mut().enumerate() {
                if let Some(effect) = effect {
                    effect.sync_modulation(slot, modulators);
                }
            }
        }
    }

    pub(crate) fn set_param(
        &mut self,
        slot: usize,
        index: usize,
        value: acacia_audio_effects::dsp::DspValue<'_>,
    ) {
        if let Some(effect) = self.slots.get_mut(slot).and_then(Option::as_mut) {
            effect.set_param(index, value);
        }
    }
}

#[cfg(test)]
#[path = "../tests/dsp/factory_control_memory.rs"]
mod factory_control_memory_tests;
pub trait EffectChainInternal: Sized {
    fn install(&mut self, slot: usize, next: Option<PreparedEffect>) -> Option<PreparedEffect>;

    fn order(&self) -> EffectOrder;
    fn slots(&self) -> &[Option<PreparedEffect>; MAX_EFFECTS];
    fn slots_mut(&mut self) -> &mut [Option<PreparedEffect>; MAX_EFFECTS];
    fn bypass_mut(&mut self) -> &mut [bool; MAX_EFFECTS];
}

impl EffectChainInternal for EffectChain {
    fn install(&mut self, slot: usize, mut next: Option<PreparedEffect>) -> Option<PreparedEffect> {
        if let (Some(next), Some(previous)) = (&mut next, &mut self.slots[slot]) {
            next.inherit_automation(previous);
        }
        self.order.install(slot, next.is_some());
        std::mem::replace(&mut self.slots[slot], next)
    }

    fn order(&self) -> EffectOrder {
        self.order
    }
    fn slots(&self) -> &[Option<PreparedEffect>; MAX_EFFECTS] {
        &self.slots
    }
    fn slots_mut(&mut self) -> &mut [Option<PreparedEffect>; MAX_EFFECTS] {
        &mut self.slots
    }
    fn bypass_mut(&mut self) -> &mut [bool; MAX_EFFECTS] {
        &mut self.bypass
    }
}

#[cfg(feature = "convolution")]
pub mod impulse_response;

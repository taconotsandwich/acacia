use super::modulation::ModulatorState;
use crate::dsp::chain::EffectChain;
use crate::dsp::{DspEffect, DspEffectKind, DspParamRange};
use crate::{MAX_MODULATORS, ModulationTarget};

type Modulators = [Option<ModulatorState>; MAX_MODULATORS];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Target {
    slot: usize,
    kind: DspEffectKind,
    index: usize,
}

fn target(modulator: &ModulatorState) -> Option<(Target, f32)> {
    match modulator.target() {
        ModulationTarget::EffectParameter {
            slot,
            kind,
            index,
            amount,
        } => Some((Target { slot, kind, index }, amount)),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
struct Base {
    target: Target,
    value: f32,
}

/// Keep authored values separate from processor values. Restoring parameters
/// after every block can change DSP state (for example a gate's hold counter).
#[derive(Debug, Default)]
pub(crate) struct EffectModulation {
    bases: [Option<Base>; MAX_MODULATORS],
}

impl EffectModulation {
    pub(crate) fn forget_slot(&mut self, slot: usize) {
        for base in &mut self.bases {
            if base.is_some_and(|base| base.target.slot == slot) {
                *base = None;
            }
        }
    }

    pub(crate) fn sync(&mut self, effects: &mut EffectChain, modulators: &Modulators) {
        for entry in &mut self.bases {
            let Some(base) = *entry else {
                continue;
            };
            if !modulators
                .iter()
                .flatten()
                .filter_map(target)
                .any(|(target, _)| target == base.target)
            {
                if let Some(effect) = effects.slots[base.target.slot]
                    .as_mut()
                    .filter(|effect| effect.kind() == base.target.kind)
                {
                    effect.set_param(base.target.index, base.value.into());
                }
                *entry = None;
            }
        }
        for (target, _) in modulators.iter().flatten().filter_map(target) {
            if self
                .bases
                .iter()
                .flatten()
                .any(|base| base.target == target)
            {
                continue;
            }
            let Some(effect) = effects
                .slots
                .get(target.slot)
                .and_then(Option::as_ref)
                .filter(|effect| effect.kind() == target.kind)
            else {
                continue;
            };
            if let Some(value) = effect.param(target.index).and_then(|value| value.float()) {
                *self
                    .bases
                    .iter_mut()
                    .find(|base| base.is_none())
                    .expect("one base per unique modulator target") = Some(Base { target, value });
            }
        }
    }

    pub(crate) fn set_param(
        &mut self,
        effects: &mut EffectChain,
        slot: usize,
        index: usize,
        value: crate::dsp::DspValue<'_>,
    ) {
        let Some(effect) = effects.slots.get_mut(slot).and_then(Option::as_mut) else {
            return;
        };
        if let Some(base) = self
            .bases
            .iter_mut()
            .flatten()
            .find(|base| base.target.slot == slot && base.target.index == index)
        {
            if let Some(value) = crate::dsp::clamp_param(effect.params(), index, value) {
                base.value = value;
            }
        } else {
            effect.set_param(index, value);
        }
    }

    pub(crate) fn tail_frames(&self, effects: &EffectChain, modulators: &Modulators) -> usize {
        if self.bases.iter().all(Option::is_none) {
            return effects.tail_frames();
        }
        let mut total = 0usize;
        for (slot, effect) in effects.slots.iter().enumerate() {
            let Some(effect) = effect.as_ref().filter(|_| !effects.bypass[slot]) else {
                continue;
            };
            let mut ranges = [DspParamRange {
                index: 0,
                min: 0.0,
                max: 0.0,
            }; MAX_MODULATORS];
            let mut count = 0;
            for base in self
                .bases
                .iter()
                .flatten()
                .filter(|base| base.target.slot == slot && base.target.kind == effect.kind())
            {
                let mut low = f64::from(base.value);
                let mut high = low;
                for modulator in modulators.iter().flatten() {
                    let Some((_, amount)) =
                        target(modulator).filter(|(target, _)| *target == base.target)
                    else {
                        continue;
                    };
                    let (min, max) = modulator.bounds();
                    let a = f64::from(min) * f64::from(amount);
                    let b = f64::from(max) * f64::from(amount);
                    low += a.min(b);
                    high += a.max(b);
                }
                let Some((min, max, _)) = effect.params()[base.target.index].float_bounds() else {
                    continue;
                };
                ranges[count] = DspParamRange {
                    index: base.target.index,
                    min: low.clamp(f64::from(min), f64::from(max)) as f32,
                    max: high.clamp(f64::from(min), f64::from(max)) as f32,
                };
                count += 1;
            }
            total = total.saturating_add(effect.tail_samples_with_params(&ranges[..count]));
        }
        total
    }
}

#[derive(Debug, Default)]
pub(crate) struct EffectModulationBlock {
    targets: [Option<(Target, f32)>; MAX_MODULATORS],
    values: Vec<[f32; MAX_MODULATORS]>,
}

impl EffectModulationBlock {
    pub(crate) fn reserve(&mut self, frames: usize) {
        if self.values.capacity() < frames {
            self.values
                .reserve(frames.saturating_sub(self.values.len()));
        }
    }

    pub(crate) fn prepare(
        &mut self,
        modulators: &mut Modulators,
        frames: usize,
        rate: u32,
        inputs: &super::sidechain::SidechainInputs,
    ) {
        self.targets = std::array::from_fn(|slot| modulators[slot].as_ref().and_then(target));
        self.values.clear();
        if self.targets.iter().all(Option::is_none) {
            return;
        }
        self.values.resize(frames, [0.0; MAX_MODULATORS]);
        for (slot, modulator) in modulators.iter_mut().enumerate() {
            if self.targets[slot].is_some() {
                let modulator = modulator.as_mut().expect("prepared modulator target");
                for (frame, values) in self.values.iter_mut().enumerate() {
                    values[slot] = modulator.next(rate, inputs.level(slot, frame));
                }
            }
        }
    }

    pub(crate) fn process(
        &self,
        effect: &mut dyn DspEffect,
        slot: usize,
        cache: &EffectModulation,
        buffer: &mut [f32],
        channels: usize,
        rate: u32,
    ) -> bool {
        if !cache
            .bases
            .iter()
            .flatten()
            .any(|base| base.target.slot == slot && base.target.kind == effect.kind())
        {
            return false;
        }
        let kind = effect.kind();
        for (frame, values) in buffer.chunks_exact_mut(channels).zip(&self.values) {
            for base in cache
                .bases
                .iter()
                .flatten()
                .filter(|base| base.target.slot == slot && base.target.kind == kind)
            {
                let delta: f64 = self
                    .targets
                    .iter()
                    .enumerate()
                    .filter_map(|(index, target)| {
                        target
                            .filter(|(target, _)| *target == base.target)
                            .map(|(_, amount)| f64::from(amount) * f64::from(values[index]))
                    })
                    .sum();
                let Some((min, max, _)) = effect.params()[base.target.index].float_bounds() else {
                    continue;
                };
                let value =
                    (f64::from(base.value) + delta).clamp(f64::from(min), f64::from(max)) as f32;
                if effect
                    .param(base.target.index)
                    .and_then(|value| value.float())
                    != Some(value)
                {
                    effect.set_param(base.target.index, value.into());
                }
            }
            effect.process(frame, 1, channels, rate);
        }
        true
    }
}

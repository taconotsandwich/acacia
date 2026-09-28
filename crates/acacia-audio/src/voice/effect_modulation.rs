use super::modulation::ModulatorState;
use crate::dsp::DspEffectKind;
use crate::{MAX_MODULATORS, ModulationCombination, ModulationTarget};

pub(crate) type Modulators = [Option<ModulatorState>; MAX_MODULATORS];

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

pub(crate) fn has_target(
    modulators: &Modulators,
    slot: usize,
    kind: DspEffectKind,
    index: usize,
) -> bool {
    let expected = Target { slot, kind, index };
    modulators
        .iter()
        .flatten()
        .filter_map(target)
        .any(|(candidate, _)| candidate == expected)
}

pub(crate) fn bounds(
    modulators: &Modulators,
    slot: usize,
    kind: DspEffectKind,
    index: usize,
    base: (f32, f32),
) -> (f64, f64) {
    let expected = Target { slot, kind, index };
    let mut range = (f64::from(base.0), f64::from(base.1));
    for modulator in modulators.iter().flatten() {
        let Some((_, amount)) = target(modulator).filter(|(candidate, _)| *candidate == expected)
        else {
            continue;
        };
        let (min, max) = modulator.bounds();
        let a = f64::from(min) * f64::from(amount);
        let b = f64::from(max) * f64::from(amount);
        range = modulator.combination().bounds(range, (a.min(b), a.max(b)));
    }
    range
}

#[derive(Debug, Default)]
pub(crate) struct EffectModulationBlock {
    targets: [Option<(Target, f32, ModulationCombination)>; MAX_MODULATORS],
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
        self.targets = std::array::from_fn(|slot| {
            modulators[slot].as_ref().and_then(|modulator| {
                target(modulator).map(|(target, amount)| (target, amount, modulator.combination()))
            })
        });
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

    pub(crate) fn apply(
        &self,
        slot: usize,
        kind: DspEffectKind,
        index: usize,
        frame: usize,
        base: f32,
    ) -> f64 {
        let target = Target { slot, kind, index };
        self.targets
            .iter()
            .enumerate()
            .filter_map(|(position, entry)| {
                entry.filter(|(candidate, _, _)| *candidate == target).map(
                    |(_, amount, combination)| {
                        (
                            combination,
                            f64::from(amount) * f64::from(self.values[frame][position]),
                        )
                    },
                )
            })
            .fold(f64::from(base), |value, (combination, source)| {
                combination.apply(value, source)
            })
    }
}

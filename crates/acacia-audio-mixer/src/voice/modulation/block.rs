use super::{ModulationCombination, ModulationTarget};

use crate::voice::effect_modulation::{Modulators, Target, target};

use crate::voice::sidechain::SidechainInputs;

use crate::MAX_MODULATORS;
use acacia_audio_effects::DspEffectKind;
test_access! {

/// Prepared sample-rate control signals, shared by voice inserts and bus chains.
#[derive(Debug, Default)]
pub(crate) struct ModulationBlock {
    targets: [Option<(ModulationTarget, ModulationCombination)>; MAX_MODULATORS],
    values: Vec<[f32; MAX_MODULATORS]>,
}
}

impl ModulationBlock {
    pub(crate) fn reserve(&mut self, frames: usize) {
        if self.values.capacity() < frames {
            self.values
                .reserve_exact(frames.saturating_sub(self.values.len()));
        }
    }

    pub(crate) fn prepare(
        &mut self,
        modulators: &mut Modulators,
        frames: usize,
        rate: u32,
        inputs: &SidechainInputs,
    ) {
        self.prepare_selected(modulators, frames, rate, inputs, false);
    }

    /// Voices evaluate transport and gain controls in their source pipeline.
    pub(crate) fn prepare_effects(
        &mut self,
        modulators: &mut Modulators,
        frames: usize,
        rate: u32,
        inputs: &SidechainInputs,
    ) {
        self.prepare_selected(modulators, frames, rate, inputs, true);
    }

    fn prepare_selected(
        &mut self,
        modulators: &mut Modulators,
        frames: usize,
        rate: u32,
        inputs: &SidechainInputs,
        effects_only: bool,
    ) {
        self.targets = std::array::from_fn(|slot| {
            modulators[slot].as_ref().and_then(|modulator| {
                (!effects_only || target(modulator.target()).is_some())
                    .then_some((modulator.target(), modulator.combination()))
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

    pub(crate) fn has(&self, target: ModulationTarget) -> bool {
        self.targets
            .iter()
            .flatten()
            .any(|(candidate, _)| *candidate == target)
    }
    test_access! {

        pub(crate) fn apply(&self, target: ModulationTarget, frame: usize, base: f32) -> f64 {
            self.apply_matching(frame, base, |candidate| {
                (candidate == target).then_some(1.0)
            })
        }
    }

    pub(crate) fn apply_effect(
        &self,
        slot: usize,
        kind: DspEffectKind,
        index: usize,
        frame: usize,
        base: f32,
    ) -> f64 {
        let expected = Target { slot, kind, index };
        self.apply_matching(frame, base, |candidate| {
            target(candidate)
                .filter(|(key, _)| *key == expected)
                .map(|(_, amount)| amount)
        })
    }

    fn apply_matching(
        &self,
        frame: usize,
        base: f32,
        amount: impl Fn(ModulationTarget) -> Option<f32>,
    ) -> f64 {
        self.targets
            .iter()
            .enumerate()
            .filter_map(|(slot, entry)| {
                let (target, combination) = (*entry)?;
                Some((
                    combination,
                    f64::from(amount(target)?) * f64::from(self.values[frame][slot]),
                ))
            })
            .fold(f64::from(base), |value, (combination, source)| {
                combination.apply(value, source)
            })
    }
}

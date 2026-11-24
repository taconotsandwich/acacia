use super::modulation::ModulatorState;
use crate::{MAX_MODULATORS, ModulationTarget};
use acacia_audio_effects::dsp::DspEffectKind;
test_access! {

pub(crate) type Modulators = [Option<ModulatorState>; MAX_MODULATORS];
}

pub fn retire_effect<T>(
    modulators: &mut [Option<T>],
    slot: usize,
    kind: DspEffectKind,
    target: impl Fn(&T) -> ModulationTarget,
) {
    for modulator in modulators {
        if modulator.as_ref().is_some_and(|value| {
            matches!(target(value), ModulationTarget::EffectParameter { slot: target_slot, kind: target_kind, .. }
                if target_slot == slot && target_kind == kind)
        }) {
            *modulator = None;
        }
    }
}
test_access! {

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) slot: usize,
    pub(super) kind: DspEffectKind,
    pub(super) index: usize,
}
}

test_access! {

pub(super) fn target(value: ModulationTarget) -> Option<(Target, f32)> {
    match value {
        ModulationTarget::EffectParameter {
            slot,
            kind,
            index,
            amount,
        } => Some((Target { slot, kind, index }, amount)),
        _ => None,
    }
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
        .filter_map(|m| target(m.target()))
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
        let Some((_, amount)) =
            target(modulator.target()).filter(|(candidate, _)| *candidate == expected)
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

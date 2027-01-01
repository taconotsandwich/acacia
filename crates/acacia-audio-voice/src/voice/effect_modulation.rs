use super::modulation::{AudioModulationTarget, MAX_MODULATORS, ModulationCombinationInternal, ModulatorState};
use acacia_audio_effects::AudioEffectParameterIdInternal as _;
use acacia_audio_effects::effects::AudioEffectKind;
pub type Modulators = [Option<ModulatorState>; MAX_MODULATORS];

pub fn retire_effect<T>(
    modulators: &mut [Option<T>],
    slot: usize,
    kind: AudioEffectKind,
    target: impl Fn(&T) -> AudioModulationTarget,
) {
    for modulator in modulators {
        let bound = modulator.as_ref().map(&target).is_some_and(|value| {
            matches!(value, AudioModulationTarget::EffectParameter { slot: bound, parameter, .. }
                if bound == slot && parameter.kind() == kind)
        });
        if bound {
            *modulator = None;
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) slot: usize,
    pub(super) kind: AudioEffectKind,
    pub(super) index: usize,
}

pub(super) fn target(value: AudioModulationTarget) -> Option<(Target, f32)> {
    match value {
        AudioModulationTarget::EffectParameter {
            slot,
            parameter,
            amount,
        } => Some((
            Target {
                slot,
                kind: parameter.kind(),
                index: parameter.index(),
            },
            amount,
        )),
        _ => None,
    }
}

pub fn has_target(modulators: &Modulators, slot: usize, kind: AudioEffectKind, index: usize) -> bool {
    let expected = Target { slot, kind, index };
    modulators
        .iter()
        .flatten()
        .filter_map(|m| target(m.target()))
        .any(|(candidate, _)| candidate == expected)
}

pub fn bounds(
    modulators: &Modulators,
    slot: usize,
    kind: AudioEffectKind,
    index: usize,
    base: (f32, f32),
) -> (f64, f64) {
    let expected = Target { slot, kind, index };
    let mut range = (f64::from(base.0), f64::from(base.1));
    for modulator in modulators.iter().flatten() {
        let Some((_, amount)) = target(modulator.target()).filter(|(candidate, _)| *candidate == expected) else {
            continue;
        };
        let (min, max) = modulator.bounds();
        let a = f64::from(min) * f64::from(amount);
        let b = f64::from(max) * f64::from(amount);
        range = modulator.combination().bounds(range, (a.min(b), a.max(b)));
    }
    range
}

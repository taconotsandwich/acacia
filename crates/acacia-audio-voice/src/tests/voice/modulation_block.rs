use super::*;
use crate::voice::modulation::{Modulator, ModulatorSource, ModulatorState};

fn constant(value: f32) -> ModulatorSource {
    ModulatorSource::Random {
        min: value,
        max: value,
        rate_hz: 0.0,
        seed: 1,
    }
}

#[test]
fn prepared_values_combine_in_slot_order_on_their_own_target_only() {
    let mut modulators: Modulators = Default::default();
    modulators[0] = Some(ModulatorState::new(Modulator::volume(constant(0.5))));
    modulators[2] = Some(ModulatorState::new(
        Modulator::volume(constant(3.0)).with_combination(ModulationCombination::Add),
    ));
    modulators[5] = Some(ModulatorState::new(Modulator::effect_parameter(
        1,
        AudioEffectKind::Limiter,
        0,
        2.0,
        constant(0.25),
    )));
    let mut block = ModulationBlock::default();
    block.prepare(&mut modulators, 2, 48_000, &SidechainInputs::default());
    assert!(block.has(ModulationTarget::Volume));
    assert!(!block.has(ModulationTarget::Pan));
    for frame in 0..2 {
        assert_eq!(block.apply(ModulationTarget::Volume, frame, 0.5), 3.25);
        assert_eq!(block.apply(ModulationTarget::Pan, frame, 0.25), 0.25);
        assert_eq!(block.apply_effect(1, AudioEffectKind::Limiter, 0, frame, 1.5), 2.0);
        assert_eq!(block.apply_effect(1, AudioEffectKind::Limiter, 1, frame, 1.5), 1.5);
        assert_eq!(block.apply_effect(0, AudioEffectKind::Limiter, 0, frame, 1.5), 1.5);
    }
}

use super::*;
use crate::voice::modulation::{AudioModulationCombination, AudioModulationTarget, AudioModulator, ModulatorState};

fn constant(value: f32) -> AudioModulator {
    AudioModulator::Random {
        min: value,
        max: value,
        rate_hz: 0.0,
        seed: 1,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}

#[test]
fn prepared_values_combine_in_slot_order_on_their_own_target_only() {
    let mut modulators: Modulators = Default::default();
    modulators[0] = Some(ModulatorState::new(constant(0.5)));
    modulators[2] = Some(ModulatorState::new(
        constant(3.0).with_combination(AudioModulationCombination::Add),
    ));
    modulators[5] = Some(ModulatorState::new(
        constant(0.25)
            .with_target(AudioModulationTarget::EffectParameter {
                slot: 1,
                parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Limiter, 0),
                amount: 2.0,
            })
            .with_combination(AudioModulationCombination::Add),
    ));
    let mut block = ModulationBlock::default();
    block.prepare(&mut modulators, 2, 48_000, &SidechainInputs::default());
    assert!(block.has(AudioModulationTarget::Volume));
    assert!(!block.has(AudioModulationTarget::Pan));
    for frame in 0..2 {
        assert_eq!(block.apply(AudioModulationTarget::Volume, frame, 0.5), 3.25);
        assert_eq!(block.apply(AudioModulationTarget::Pan, frame, 0.25), 0.25);
        assert_eq!(block.apply_effect(1, AudioEffectKind::Limiter, 0, frame, 1.5), 2.0);
        assert_eq!(block.apply_effect(1, AudioEffectKind::Limiter, 1, frame, 1.5), 1.5);
        assert_eq!(block.apply_effect(0, AudioEffectKind::Limiter, 0, frame, 1.5), 1.5);
    }
}

use super::*;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_effects::AudioEffectKind;

const LFO: AudioModulator = AudioModulator::Lfo {
    waveform: AudioLfoWaveform::Sine,
    frequency_hz: 2.0,
    phase: 0.0,
    min: 0.0,
    max: 1.0,
    target: AudioModulationTarget::Volume,
    combination: AudioModulationCombination::Multiply,
};

fn sidechain(invert: bool) -> AudioModulator {
    AudioModulator::Sidechain {
        key_bus: acacia_audio_core::AudioBusId::from_raw(3),
        attack_seconds: 0.0,
        release_seconds: 0.0,
        floor_db: -40.0,
        ceiling_db: 0.0,
        min: 0.25,
        max: 0.75,
        inverted: invert,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}

#[test]
fn effect_modulators_refuse_lookahead_and_out_of_range_parameters_only() {
    let effect = |slot, kind, index, amount| {
        LFO.with_target(AudioModulationTarget::EffectParameter {
            slot,
            parameter: acacia_audio_effects::engine::effect_parameter(kind, index),
            amount,
        })
        .with_combination(AudioModulationCombination::Add)
        .validate()
    };
    for (slot, kind, index) in [
        (0, AudioEffectKind::MultibandDynamics, 0),
        (0, AudioEffectKind::Limiter, 0),
        (
            0,
            AudioEffectKind::Custom,
            acacia_audio_effects::effects::MultibandDynamics::LOOKAHEAD_MS,
        ),
        (
            acacia_audio_effects::MAX_EFFECTS - 1,
            AudioEffectKind::Custom,
            acacia_audio_effects::effects::MAX_AUDIO_EFFECT_PARAMETERS - 1,
        ),
    ] {
        assert!(effect(slot, kind, index, -2.0).is_ok(), "{kind:?} {slot} {index}");
    }
    for (slot, kind, index, amount) in [
        (
            0,
            AudioEffectKind::MultibandDynamics,
            acacia_audio_effects::effects::MultibandDynamics::LOOKAHEAD_MS,
            1.0,
        ),
        (
            0,
            AudioEffectKind::Limiter,
            acacia_audio_effects::effects::Limiter::LOOKAHEAD_MS,
            1.0,
        ),
        (acacia_audio_effects::MAX_EFFECTS, AudioEffectKind::Limiter, 0, 1.0),
        (0, AudioEffectKind::Limiter, 0, f32::NAN),
        (
            0,
            AudioEffectKind::Custom,
            acacia_audio_effects::effects::MAX_AUDIO_EFFECT_PARAMETERS,
            1.0,
        ),
        (
            0,
            AudioEffectKind::Limiter,
            acacia_audio_effects::engine::effect_params(AudioEffectKind::Limiter).len(),
            1.0,
        ),
    ] {
        assert!(
            effect(slot, kind, index, amount).is_err(),
            "{kind:?} {slot} {index} {amount}"
        );
    }
}

#[test]
fn sidechain_levels_map_from_floor_to_ceiling_onto_the_output_range() {
    for (input, plain, inverted) in [
        (1.0, 0.75, 0.25),
        (0.001, 0.25, 0.75),
        (0.0, 0.25, 0.75),
        (4.0, 0.75, 0.25),
    ] {
        for (invert, expected) in [(false, plain), (true, inverted)] {
            let mut state = ModulatorState::new(sidechain(invert));
            assert_eq!(state.next(48_000, input), expected, "{input} {invert}");
        }
    }
    let mut state = ModulatorState::new(sidechain(false));
    assert!((state.next(48_000, 0.1) - 0.5).abs() < 1e-5);
}

#[test]
fn an_envelope_attacks_holds_decays_sustains_and_releases_in_seconds() {
    let mut state = ModulatorState::new(AudioModulator::Ahdsr {
        attack_seconds: 0.5,
        hold_seconds: 0.25,
        decay_seconds: 0.5,
        sustain: 0.5,
        release_seconds: 1.0,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    });
    let mut values: Vec<f32> = (0..7).map(|_| state.next(4, 0.0)).collect();
    state.key_off();
    values.extend((0..6).map(|_| state.next(4, 0.0)));
    assert_eq!(
        values,
        [0.0, 0.5, 1.0, 1.0, 0.75, 0.5, 0.5, 0.5, 0.375, 0.25, 0.125, 0.0, 0.0]
    );
}

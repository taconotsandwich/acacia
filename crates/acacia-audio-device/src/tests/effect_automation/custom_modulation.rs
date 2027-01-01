use super::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_voice::{
    voice::modulation::AudioLfoWaveform, voice::modulation::AudioModulation,
    voice::modulation::AudioModulationCombination, voice::modulation::AudioModulationTarget,
    voice::modulation::AudioModulator, voice::preset::AudioPreset,
};

use acacia_audio_mixer_control::test_effect::TypedEffect;

fn custom_bus() -> Harness {
    let mut h = Harness::gain(true);
    h.mixer.remove_effect(h.effect).unwrap();
    h.effect = h
        .mixer
        .add_custom_effect(AudioBusId::MASTER, |_, _, _| Box::new(TypedEffect::new()))
        .unwrap();
    h.kind = AudioEffectKind::Custom;
    h
}

fn definition(index: usize) -> AudioModulator {
    AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Saw,
        frequency_hz: 250.0,
        phase: 0.0,
        min: 0.0,
        max: 1.0,
        target: AudioModulationTarget::EffectParameter {
            slot: 0,
            parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Custom, index),
            amount: 0.5,
        },
        combination: AudioModulationCombination::Add,
    }
}

fn install(h: &mut Harness, definition: AudioModulator) -> Result<Option<AudioModulation>, AudioError> {
    h.mixer.set_modulator(AudioBusId::MASTER, 0, Some(definition))
}

#[test]
fn custom_modulation_uses_dynamic_bounds_clock_curves_and_preserves_base_values() {
    for chunk in [1, 3, 4, 32] {
        let mut h = custom_bus();
        h.set(0, 0.75);
        let handle = install(&mut h, definition(0)).unwrap().unwrap();
        let curve = h.schedule(0, &[point(0, 0.25), point(8, 1.25)]).unwrap();
        let mut samples = [0.0; 20];
        for block in samples.chunks_mut(chunk) {
            h.render(block);
        }
        for (frame, sample) in samples.into_iter().enumerate() {
            let expected = 0.1 * (0.25 + (frame.min(8) as f32 / 8.0) + 0.125 * (frame % 4) as f32);
            assert!(
                (sample - expected).abs() < 1e-6,
                "{chunk} {frame}: {sample} != {expected}"
            );
        }
        h.cancel(curve).unwrap();
        assert!((h.sample() - 0.075).abs() < 1e-6);
        h.bypass(true);
        for _ in 0..3 {
            assert_eq!(h.sample(), 0.1);
        }
        h.bypass(false);
        assert!((h.sample() - 0.075).abs() < 1e-6);
        assert_eq!(h.mixer.modulator(handle).unwrap(), definition(0));
        h.mixer.set_modulator(AudioBusId::MASTER, handle.slot(), None).unwrap();
        assert!((h.sample() - 0.075).abs() < 1e-6);
    }
}

#[test]
fn custom_modulation_rejects_non_float_missing_and_uninstalled_parameters_atomically() {
    let mut h = Harness::gain(true);
    h.sample();
    assert!(install(&mut h, definition(0)).is_err());
    assert!(h.rx.is_empty());
    let mut h = custom_bus();
    let handle = install(&mut h, definition(0)).unwrap().unwrap();
    h.sample();
    for index in [1, 2, 3, 4, 63, 64] {
        assert!(install(&mut h, definition(index)).is_err());
        assert_eq!(h.mixer.modulator(handle).unwrap(), definition(0));
        assert!(h.rx.is_empty());
    }
    let absent = definition(0).with_target(AudioModulationTarget::EffectParameter {
        slot: 7,
        parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Custom, 0),
        amount: 0.5,
    });
    assert!(install(&mut h, absent).is_err());
    assert!(h.rx.is_empty());
    assert!((h.sample() - 0.1125).abs() < 1e-6);
    for _ in 0..32 {
        h.audio.set_volume(h.voice, 1.0, AudioFade::IMMEDIATE).unwrap();
    }
    assert!(matches!(
        install(&mut h, definition(0)),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(h.mixer.modulator(handle).unwrap(), definition(0));
    assert!((h.sample() - 0.125).abs() < 1e-6);
}

#[test]
fn custom_modulation_clamps_to_processor_bounds_and_retires_with_its_effect() {
    let mut h = custom_bus();
    let definition = AudioModulator::Random {
        min: 16.0,
        max: 16.0,
        rate_hz: 0.0,
        seed: 0,
        target: definition(0).target(),
        combination: definition(0).combination(),
    };
    let handle = install(&mut h, definition).unwrap().unwrap();
    assert!((h.sample() - 0.4).abs() < 1e-6);
    h.mixer.remove_effect(h.effect).unwrap();
    h.effect = h
        .mixer
        .add_custom_effect(AudioBusId::MASTER, |_, _, _| Box::new(TypedEffect::new()))
        .unwrap();
    assert!(h.mixer.modulator(handle).is_err());
    assert_eq!(h.sample(), 0.1);
}

#[test]
fn custom_modulation_requires_installed_metadata_instead_of_a_builtin_preset() {
    let mut h = Harness::gain(false);
    h.audio.remove_effect(h.effect).unwrap();
    h.effect = h
        .audio
        .add_custom_effect(h.voice, |_, _, _| Box::new(TypedEffect::new()))
        .unwrap();
    h.sample();
    let preset = AudioPreset {
        modulators: vec![Some(definition(0))],
        ..Default::default()
    };
    assert!(h.audio.apply_preset(h.voice, &preset).is_err());
    assert!(h.rx.is_empty());
    assert_eq!(h.sample(), 0.1);
}

use super::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::clock::automation::control::ClockAutomationTargetInternal;
use acacia_audio_voice::{
    voice::modulation::AudioModulation, voice::modulation::LfoWaveform, voice::modulation::ModulationTarget,
    voice::preset::AudioPreset,
};

use acacia_audio_mixer_control::test_effect::TypedEffect;

fn custom(bus: bool) -> Harness {
    let mut h = Harness::gain(bus);
    if bus {
        h.mixer.remove_effect(h.effect)
    } else {
        h.audio.remove_effect(h.effect)
    }
    .unwrap();
    h.effect = if bus {
        h.mixer
            .add_custom_effect(AudioBusId(0), |_, _, _| Box::new(TypedEffect::new()))
    } else {
        h.audio
            .add_custom_effect(h.voice, |_, _, _| Box::new(TypedEffect::new()))
    }
    .unwrap();
    h
}

fn definition(index: usize) -> Modulator {
    Modulator::effect_parameter(
        0,
        AudioEffectKind::Custom,
        index,
        0.5,
        ModulatorSource::Lfo {
            waveform: LfoWaveform::Saw,
            frequency_hz: 250.0,
            phase: 0.0,
            min: 0.0,
            max: 1.0,
        },
    )
}

fn install(h: &mut Harness, definition: Modulator) -> Result<Option<AudioModulation>, AudioError> {
    if h.target(0).is_bus() {
        h.mixer.set_modulator(AudioBusId(0), 0, Some(definition))
    } else {
        h.audio.set_modulator(h.voice, 0, Some(definition))
    }
}

fn read(h: &Harness, handle: AudioModulation) -> Result<Modulator, AudioError> {
    if h.target(0).is_bus() {
        h.mixer.modulator(handle)
    } else {
        h.audio.modulator(handle)
    }
}

#[test]
fn custom_modulation_uses_dynamic_bounds_clock_curves_and_preserves_base_values() {
    for bus in [false, true] {
        for chunk in [1, 3, 4, 32] {
            let mut h = custom(bus);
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
                    "{bus} {chunk} {frame}: {sample} != {expected}"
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
            assert_eq!(read(&h, handle).unwrap(), definition(0));
            if bus {
                h.mixer.remove_modulator(handle)
            } else {
                h.audio.remove_modulator(handle)
            }
            .unwrap();
            assert!((h.sample() - 0.075).abs() < 1e-6);
        }
    }
}

#[test]
fn custom_modulation_rejects_non_float_missing_and_uninstalled_parameters_atomically() {
    for bus in [false, true] {
        let mut h = Harness::gain(bus);
        h.sample();
        assert!(install(&mut h, definition(0)).is_err());
        assert!(h.rx.is_empty());
        let mut h = custom(bus);
        let handle = install(&mut h, definition(0)).unwrap().unwrap();
        h.sample();
        for index in [1, 2, 3, 4, 63, 64] {
            assert!(install(&mut h, definition(index)).is_err());
            assert_eq!(read(&h, handle).unwrap(), definition(0));
            assert!(h.rx.is_empty());
        }
        let mut absent = definition(0);
        if let ModulationTarget::EffectParameter { slot, .. } = &mut absent.target {
            *slot = 7;
        }
        assert!(install(&mut h, absent).is_err());
        assert!(h.rx.is_empty());
        assert!((h.sample() - 0.1125).abs() < 1e-6);
        for _ in 0..32 {
            h.audio.set_volume(h.voice, 1.0, AudioFade::NONE).unwrap();
        }
        assert!(matches!(
            install(&mut h, definition(0)),
            Err(AudioError::CommandQueueFull)
        ));
        assert_eq!(read(&h, handle).unwrap(), definition(0));
        assert!((h.sample() - 0.125).abs() < 1e-6);
    }
}

#[test]
fn custom_modulation_clamps_to_processor_bounds_and_retires_with_its_effect() {
    for bus in [false, true] {
        let mut h = custom(bus);
        let mut definition = definition(0);
        definition.source = ModulatorSource::Random {
            min: 16.0,
            max: 16.0,
            rate_hz: 0.0,
            seed: 0,
        };
        let handle = install(&mut h, definition).unwrap().unwrap();
        assert!((h.sample() - 0.4).abs() < 1e-6);
        if bus {
            h.mixer.remove_effect(h.effect)
        } else {
            h.audio.remove_effect(h.effect)
        }
        .unwrap();
        h.effect = if bus {
            h.mixer
                .add_custom_effect(AudioBusId(0), |_, _, _| Box::new(TypedEffect::new()))
        } else {
            h.audio
                .add_custom_effect(h.voice, |_, _, _| Box::new(TypedEffect::new()))
        }
        .unwrap();
        assert!(read(&h, handle).is_err());
        assert_eq!(h.sample(), 0.1);
    }
}

#[test]
fn custom_modulation_requires_installed_metadata_instead_of_a_builtin_preset() {
    let mut h = custom(false);
    let handle = install(&mut h, definition(0)).unwrap().unwrap();
    h.sample();
    let preset = AudioPreset {
        modulators: vec![Some(definition(0))],
        ..Default::default()
    };
    assert!(h.audio.apply_preset(h.voice, &preset).is_err());
    assert!(h.rx.is_empty());
    assert_eq!(read(&h, handle).unwrap(), definition(0));
    assert!((h.sample() - 0.1125).abs() < 1e-6);
}

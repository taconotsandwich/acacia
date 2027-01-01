use super::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::clock::automation::control::AudioAutomationTargetInternal;
#[cfg(feature = "convolution")]
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_voice::{
    voice::modulation::AudioLfoWaveform, voice::modulation::AudioModulation,
    voice::modulation::AudioModulationCombination, voice::modulation::AudioModulationTarget,
    voice::modulation::AudioModulator, voice::preset::AudioPreset,
};

fn constant(value: f32) -> AudioModulator {
    AudioModulator::Random {
        min: value,
        max: value,
        rate_hz: 0.0,
        seed: 0,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}

fn install_bus(h: &mut Harness, slot: usize, definition: AudioModulator) -> AudioModulation {
    h.mixer
        .set_modulator(AudioBusId::MASTER, slot, Some(definition))
        .unwrap()
        .unwrap()
}

fn apply_voice_preset(h: &mut Harness, effect: AudioEffectConfig, modulators: Vec<Option<AudioModulator>>) {
    h.audio
        .apply_preset(
            h.voice,
            &AudioPreset {
                effects: vec![effect.into()],
                modulators,
                ..Default::default()
            },
        )
        .unwrap();
    h.effect = h.audio.effect_handle(h.voice, 0).unwrap();
}

fn definition(h: &Harness, handle: AudioModulation) -> Result<AudioModulator, AudioError> {
    if h.target(0).is_bus() {
        h.mixer.modulator(handle)
    } else {
        h.audio.modulator(handle)
    }
}

fn remove_effect(h: &mut Harness) -> Result<(), AudioError> {
    if h.target(0).is_bus() {
        h.mixer.remove_effect(h.effect)
    } else {
        h.audio.remove_effect(h.effect)
    }
}

fn add_effect(h: &mut Harness, config: AudioEffectConfig) {
    h.effect = if h.target(0).is_bus() {
        h.mixer.add_effect(AudioBusId::MASTER, &config)
    } else {
        h.audio.add_effect(h.voice, &config)
    }
    .unwrap();
}

fn assert_retired(h: &mut Harness, handle: AudioModulation) {
    assert!(definition(h, handle).is_err());
    let results = if h.target(0).is_bus() {
        assert_eq!(
            h.mixer.modulator_handle(AudioBusId::MASTER, handle.slot()).unwrap(),
            None
        );
        [h.mixer.restart_modulator(handle), h.mixer.release_modulator(handle)]
    } else {
        assert_eq!(h.audio.modulator_handle(h.voice, handle.slot()).unwrap(), None);
        [h.audio.restart_modulator(handle), h.audio.release_modulator(handle)]
    };
    assert!(results.into_iter().all(|result| result.is_err()));
}

#[test]
fn effect_modulation_lifetime_retires_on_removal_before_same_kind_reuse() {
    let effect_mod = constant(1.0)
        .with_target(AudioModulationTarget::EffectParameter {
            slot: 0,
            parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Gain, 0),
            amount: 6.0,
        })
        .with_combination(AudioModulationCombination::Add);
    let volume_mod = constant(0.5);
    let next_mod = constant(1.0)
        .with_target(AudioModulationTarget::EffectParameter {
            slot: 0,
            parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Gain, 0),
            amount: 3.0,
        })
        .with_combination(AudioModulationCombination::Add);
    for bus in [false, true] {
        let mut h = Harness::gain(bus);
        let (effect, volume) = if bus {
            (install_bus(&mut h, 0, effect_mod), install_bus(&mut h, 1, volume_mod))
        } else {
            apply_voice_preset(
                &mut h,
                AudioEffectConfig::Gain { gain_db: 3.0 },
                vec![Some(effect_mod), Some(volume_mod)],
            );
            (
                h.audio.modulator_handle(h.voice, 0).unwrap().unwrap(),
                h.audio.modulator_handle(h.voice, 1).unwrap().unwrap(),
            )
        };
        assert!((h.sample() - 0.05 * db(9.0)).abs() < 1e-6);
        remove_effect(&mut h).unwrap();
        assert_retired(&mut h, effect);
        assert!(definition(&h, volume).is_ok());
        add_effect(&mut h, AudioEffectConfig::Gain { gain_db: 2.0 });
        assert_retired(&mut h, effect);
        assert!((h.sample() - 0.05 * db(2.0)).abs() < 1e-6);
        let replacement = if bus {
            install_bus(&mut h, 0, next_mod)
        } else {
            apply_voice_preset(
                &mut h,
                AudioEffectConfig::Gain { gain_db: 2.0 },
                vec![Some(next_mod), Some(volume_mod)],
            );
            h.audio.modulator_handle(h.voice, 0).unwrap().unwrap()
        };
        assert_ne!(effect, replacement);
        assert!((h.sample() - 0.05 * db(5.0)).abs() < 1e-6);
    }
}

#[test]
fn effect_modulation_lifetime_bus_replacement_retires_only_bound_slots() {
    let mut h = Harness::gain(true);
    let gain = install_bus(
        &mut h,
        0,
        constant(1.0)
            .with_target(AudioModulationTarget::EffectParameter {
                slot: 0,
                parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Gain, 0),
                amount: 6.0,
            })
            .with_combination(AudioModulationCombination::Add),
    );
    let pan = install_bus(
        &mut h,
        1,
        constant(1.0)
            .with_target(AudioModulationTarget::EffectParameter {
                slot: 0,
                parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Pan, 0),
                amount: 0.5,
            })
            .with_combination(AudioModulationCombination::Add),
    );
    h.sample();
    h.mixer
        .set_effect(AudioBusId::MASTER, 0, Some(&AudioEffectConfig::Gain { gain_db: 2.0 }))
        .unwrap();
    assert_retired(&mut h, gain);
    assert!(definition(&h, pan).is_ok());
    assert!((h.sample() - 0.1 * db(2.0)).abs() < 1e-6);
    h.mixer
        .set_effect(AudioBusId::MASTER, 0, Some(&AudioEffectConfig::Pan { pan: 0.0 }))
        .unwrap();
    h.effect = h.mixer.effect_handle(AudioBusId::MASTER, 0).unwrap();
    assert!(definition(&h, pan).is_ok());
    h.sample();
    remove_effect(&mut h).unwrap();
    assert_retired(&mut h, pan);
    h.sample();
}

#[test]
fn effect_modulation_lifetime_failed_removal_preserves_binding_and_phase() {
    let lfo = AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Saw,
        frequency_hz: 250.0,
        phase: 0.0,
        min: 0.0,
        max: 1.0,
        target: AudioModulationTarget::EffectParameter {
            slot: 0,
            parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Gain, 0),
            amount: 8.0,
        },
        combination: AudioModulationCombination::Add,
    };
    for bus in [false, true] {
        let mut h = Harness::gain(bus);
        let handle = if bus {
            install_bus(&mut h, 0, lfo)
        } else {
            apply_voice_preset(&mut h, AudioEffectConfig::Gain { gain_db: 3.0 }, vec![Some(lfo)]);
            h.audio.modulator_handle(h.voice, 0).unwrap().unwrap()
        };
        assert!((h.sample() - 0.1 * db(3.0)).abs() < 1e-6);
        for _ in 0..32 {
            h.audio.set_volume(h.voice, 1.0, AudioFade::IMMEDIATE).unwrap();
        }
        assert!(matches!(remove_effect(&mut h), Err(AudioError::CommandQueueFull)));
        assert!(definition(&h, handle).is_ok());
        assert!((h.sample() - 0.1 * db(5.0)).abs() < 1e-6);
        remove_effect(&mut h).unwrap();
        assert_retired(&mut h, handle);
        assert!((h.sample() - 0.1).abs() < 1e-6);
    }
}

#[test]
#[cfg(feature = "convolution")]
fn effect_modulation_lifetime_impulse_reloads_preserve_handle_and_control_signal() {
    let impulse = AudioClip::buffered(Arc::from([1.0]), 1000, 1, 1, 0.001);
    let conv_mod = constant(1.0)
        .with_target(AudioModulationTarget::EffectParameter {
            slot: 0,
            parameter: acacia_audio_effects::engine::effect_parameter(
                AudioEffectKind::ConvolutionReverb,
                acacia_audio_effects::effects::ConvolutionReverb::GAIN_DB,
            ),
            amount: 6.0,
        })
        .with_combination(AudioModulationCombination::Add);
    for bus in [false, true] {
        let config = AudioEffectConfig::ConvolutionReverb {
            ir: String::new(),
            mix: 1.0,
            gain_db: 0.0,
        };
        let mut h = Harness::new(bus, config.clone(), &[0.1; 4], true);
        let handle = if bus {
            install_bus(&mut h, 0, conv_mod)
        } else {
            let mut preset_config = config;
            if let AudioEffectConfig::ConvolutionReverb { ir, .. } = &mut preset_config {
                *ir = "room".into();
            }
            apply_voice_preset(&mut h, preset_config, vec![Some(conv_mod)]);
            let initial = acacia_loader::Handle::new(acacia_core::AssetId::new());
            acacia_loader::engine::handle_set_loading(&initial);
            acacia_loader::engine::handle_set_loaded(&initial, impulse.clone());
            h.audio.update_impulse_responses(|_| Ok(initial.clone()));
            h.effect = h.audio.effect_handle(h.voice, 0).unwrap();
            h.audio.modulator_handle(h.voice, 0).unwrap().unwrap()
        };
        for _ in 0..2 {
            if bus {
                h.mixer.set_impulse_response(h.effect, &impulse)
            } else {
                h.audio.set_impulse_response(h.effect, &impulse)
            }
            .unwrap();
            assert!(definition(&h, handle).is_ok());
            let mut output = [0.0; 128];
            h.render(&mut output);
            assert!((output[127] - 0.1 * db(6.0)).abs() < 1e-5, "{bus}: {}", output[127]);
        }
        remove_effect(&mut h).unwrap();
        assert_retired(&mut h, handle);
        h.sample();
    }
}

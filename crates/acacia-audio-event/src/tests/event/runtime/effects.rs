use super::*;
use acacia_audio_clock::Quantization;
#[cfg(feature = "convolution")]
use acacia_audio_core::engine::AssetReferences;
use acacia_audio_core::engine::Validate;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_voice::voice::modulation::AudioModulator;
use acacia_audio_voice::voice::modulation::{AudioLfoWaveform, AudioModulationCombination, AudioModulationTarget};

fn event() -> AudioEventDefinition {
    let mut definition = definition(Instrument::Single { clip: "tone".into() });
    definition.effects = vec![AudioEffectConfig::Gain { gain_db: -6.0 }.into()];
    definition.modulators = vec![AudioModulator::Random {
        min: 1.0,
        max: 1.0,
        rate_hz: 0.0,
        seed: 0,
        target: AudioModulationTarget::EffectParameter {
            slot: 0,
            parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Gain, 0),
            amount: 3.0,
        },
        combination: AudioModulationCombination::Add,
    }];
    definition
}

fn assert_level(output: &[f32], gain: f32) {
    let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * gain;
    assert!(
        output.iter().all(|sample| (sample - expected).abs() < 1e-5),
        "{output:?} != {expected}"
    );
}

fn db(value: f32) -> f32 {
    10.0_f32.powf(value / 20.0)
}

#[test]
fn authored_effects_roundtrip_and_start_atomically_with_modulation() {
    let mut definition = event();
    definition.effects[0].parameters = vec![(0, (-9.0).into()), (0, (-12.0).into())];
    let decoded: AudioEventDefinition = toml::from_str(&toml::to_string(&definition).unwrap()).unwrap();
    assert_eq!(decoded, definition);
    assert_eq!(
        AudioEventDefinition::from_value(acacia_binary::to_value(&definition).unwrap()).unwrap(),
        definition
    );
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let id = h.events.create(Arc::new(definition)).unwrap();
    assert_eq!(h.events.effect_count(id).unwrap(), 1);
    assert_eq!(h.events.effect_kind(id, 0).unwrap(), AudioEffectKind::Gain);
    assert_eq!(
        acacia_audio_effects::engine::float_value(&h.events.effect_param(id, 0, 0).unwrap()).unwrap(),
        -12.0
    );
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_level(&h.render(8), db(-9.0));
    h.events.set_effect_param(id, 0, 0, -6.0).unwrap();
    h.tick();
    assert_level(&h.render(8), db(-3.0));
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(240);
    h.tick();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_level(&h.render(8), db(-3.0));
    h.events.set_effect_bypass(id, 0, true).unwrap();
    h.tick();
    assert_level(&h.render(8), 1.0);
    assert!(h.events.effect_bypass(id, 0).unwrap());
    assert_eq!(
        acacia_audio_effects::engine::float_value(&h.events.effect_param(id, 0, 0).unwrap()).unwrap(),
        -6.0
    );
}

#[test]
fn event_effect_queue_retries_each_parameter_and_bypass_for_every_voice() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let mut definition = event();
    definition.instrument = Instrument::Scatterer {
        clips: vec!["tone".into()],
        interval_seconds: (0.0, 0.0),
        spread: 0.0,
        count: 2,
    };
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_level(&h.render(1), db(-3.0));
    h.tick();
    assert_level(&h.render(1), 2.0 * db(-3.0));
    h.events.set_effect_param(id, 0, 0, -9.0).unwrap();
    h.events.set_effect_bypass(id, 0, true).unwrap();
    for gain in [db(-6.0) + db(-3.0), 1.0 + db(-3.0), 1.0 + db(-6.0), 2.0] {
        h.tick();
        assert_eq!(h.receiver.len(), 1);
        assert_level(&h.render(1), gain);
    }
    h.tick();
    assert!(h.receiver.is_empty());
    assert!(h.events.instance(id).unwrap().error().is_none());
    h.events.set_effect_bypass(id, 0, false).unwrap();
    for gain in [1.0 + db(-6.0), 2.0 * db(-6.0)] {
        h.tick();
        assert_level(&h.render(1), gain);
    }
}

#[test]
fn event_effect_edits_do_not_restart_modulator_phase() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let mut definition = event();
    definition.modulators[0] = AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Saw,
        frequency_hz: 1000.0,
        min: 0.0,
        max: 1.0,
        phase: 0.0,
        target: definition.modulators[0].target(),
        combination: definition.modulators[0].combination(),
    };
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(12);
    h.events.set_effect_param(id, 0, 0, -9.0).unwrap();
    h.tick();
    assert_level(&h.render(1), db(-9.0 + 0.75));
    h.tick();
    assert!(h.receiver.is_empty());
}

#[test]
fn event_effect_validation_matches_built_processors_and_rejects_invalid_edits() {
    for &kind in AudioEffectKind::ALL {
        let Ok(config) = AudioEffectConfig::for_kind(kind) else {
            continue;
        };
        let mut definition = event();
        definition.modulators.clear();
        definition.effects = vec![config.clone().into()];
        let mut h = Harness::new(8);
        let id = h.events.create(Arc::new(definition)).unwrap();
        let processor = config
            .build(64, 2, 48_000, &acacia_audio_core::AudioMemory::default())
            .unwrap();
        for index in 0..processor.params().len() {
            assert_eq!(
                acacia_audio_effects::engine::float_value(&h.events.effect_param(id, 0, index).unwrap()).unwrap(),
                processor
                    .param(index)
                    .and_then(|value| acacia_audio_effects::engine::float_value(&value))
                    .unwrap()
            );
            h.events.set_effect_param(id, 0, index, f32::MAX).unwrap();
            assert_eq!(
                acacia_audio_effects::engine::float_value(&h.events.effect_param(id, 0, index).unwrap()).unwrap(),
                acacia_audio_effects::engine::float_bounds(&processor.params()[index])
                    .unwrap()
                    .1
            );
        }
        for (slot, index, value) in [(8, 0, 0.0), (0, 255, 0.0), (0, 0, f32::NAN)] {
            assert!(h.events.set_effect_param(id, slot, index, value).is_err());
        }
        assert!(h.events.set_effect_bypass(id, 8, false).is_err());
        h.events.release(id).unwrap();
        assert!(h.events.effect_count(id).is_err());
        assert!(h.events.effect_param(id, 0, 0).is_err());
        assert!(h.events.set_effect_param(id, 0, 0, 0.0).is_err());
        assert!(h.events.effect_bypass(id, 0).is_err());
    }
    let mut definition = event();
    definition.effects = vec![AudioEffectConfig::Gain { gain_db: 0.0 }.into(); 9];
    assert!(definition.validate().is_err());
    definition.effects.truncate(1);
    definition.effects[0].effect = AudioEffectConfig::Gain { gain_db: f32::NAN }.into();
    assert!(definition.validate().is_err());
    definition.effects[0].effect = AudioEffectConfig::Gain { gain_db: 0.0 }.into();
    definition.effects[0].parameters = vec![(1, 0.0.into())];
    assert!(definition.validate().is_err());
}

#[cfg(feature = "convolution")]
#[test]
fn event_asset_references_include_impulse_responses_and_rewrite_in_place() {
    let mut definition = event();
    definition.effects.push(
        AudioEffectConfig::ConvolutionReverb {
            ir: "room.wav".into(),
            mix: 0.5,
            gain_db: 0.0,
        }
        .into(),
    );
    definition.effects.push(
        AudioEffectConfig::ConvolutionReverb {
            ir: String::new(),
            mix: 0.5,
            gain_db: 0.0,
        }
        .into(),
    );
    let mut references = definition.asset_references_mut();
    assert_eq!(
        references.iter().map(|r| r.as_str()).collect::<Vec<_>>(),
        ["tone", "room.wav"]
    );
    *references[0] = "resolved-tone".into();
    *references[1] = "resolved-room".into();
    assert_eq!(
        definition.instrument,
        Instrument::Single {
            clip: "resolved-tone".into()
        }
    );
    assert!(
        matches!(definition.effects[1].effect.builtin(), Some(AudioEffectConfig::ConvolutionReverb { ir, .. }) if ir == "resolved-room")
    );
}

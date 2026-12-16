#[cfg(test)]
use crate::processor::AudioProcessors;
#[cfg(test)]
use acacia_audio_core::RenderLimits;
#[cfg(test)]
use acacia_audio_effects::effects::AudioEffectParameterValue;
use acacia_audio_mixer::preset::effect::EffectPresetInternal;
use acacia_audio_mixer::processor::registry::AudioProcessorId;
#[cfg(test)]
use acacia_audio_voice::voice::preset::AudioEffectPreset;
#[cfg(test)]
use acacia_audio_voice::voice::preset::EffectDefinition;
use acacia_benchmark_support::audio_processor_fixture as test_fixture;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::borrow::Cow;
use std::sync::{Arc, atomic::Ordering};

fn registered() -> (
    crate::AudioState,
    AudioProcessors,
    AudioProcessorId,
    Arc<test_fixture::Counters>,
) {
    let (sender, _receiver) = crossbeam_channel::bounded(8);
    let audio = crate::AudioState::new(sender, &acacia_audio_mixer::config::AudioMixerSettings::default());
    let processors = audio.processors().unwrap().clone();
    let counts = Arc::new(test_fixture::Counters::default());
    let parameters = test_fixture::parameters();
    let descriptor = test_fixture::descriptor(&counts, &parameters);
    // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
    let id = unsafe {
        processors
            .lock()
            .register_effect("preset gain", &descriptor, &audio.memory())
    }
    .unwrap();
    (audio, processors, id, counts)
}

fn preset(parameters: Vec<(usize, AudioEffectParameterValue<'static>)>) -> AudioEffectPreset {
    AudioEffectPreset {
        effect: EffectDefinition::Registered {
            processor: "preset gain".into(),
        },
        parameters,
        bypass: false,
    }
}

#[test]
fn named_preset_copies_typed_values_and_renders_after_unregister() {
    let (mut audio, processors, id, counts) = registered();
    let mut preset = preset(vec![
        (0, AudioEffectParameterValue::Float(2.0)),
        (1, AudioEffectParameterValue::Integer(3)),
        (2, AudioEffectParameterValue::Boolean(true)),
        (3, AudioEffectParameterValue::Data(Cow::Owned(vec![2, 7]))),
    ]);
    let prepared = preset
        .prepare(&processors, RenderLimits::new(16, 2), 48_000, &audio.memory())
        .unwrap();
    let AudioEffectParameterValue::Data(data) = &mut preset.parameters[3].1 else {
        unreachable!()
    };
    data.to_mut().fill(0);
    assert_eq!(
        prepared.effect().param(3),
        Some(AudioEffectParameterValue::Data(Cow::Borrowed(&[2, 7])))
    );
    drop(processors.lock().unregister(&mut audio, id).unwrap());
    assert!(
        preset
            .prepare(&processors, RenderLimits::new(16, 2), 48_000, &audio.memory())
            .is_err()
    );
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    let mut effect = prepared.into_effect();
    let mut samples = [0.25; 8];
    let operations = measure_memory_operations(|| {
        effect.process(&mut samples, 4, 2, 48_000, None);
    });
    assert_eq!(samples, [3.0; 8]);
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(effect);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
}

#[test]
fn wrong_preset_parameter_types_reject_before_factory_creation() {
    let (audio, processors, _id, counts) = registered();
    let memory = audio.memory();
    let retained = memory.usage(None).reserved_bytes;
    for parameter in [
        (0, AudioEffectParameterValue::Integer(1)),
        (1, AudioEffectParameterValue::Float(1.0)),
        (2, AudioEffectParameterValue::Integer(1)),
        (3, AudioEffectParameterValue::Data(Cow::Owned(vec![0; 9]))),
        (4, AudioEffectParameterValue::Float(1.0)),
        (0, AudioEffectParameterValue::Float(f32::NAN)),
    ] {
        let preset = preset(vec![parameter]);
        let operations = measure_memory_operations(|| {
            assert!(
                preset
                    .prepare(&processors, RenderLimits::new(16, 2), 48_000, &memory)
                    .is_err()
            );
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(counts.created.load(Ordering::Relaxed), 0);
        assert_eq!(memory.usage(None).reserved_bytes, retained);
    }
    let preset = preset(vec![
        (0, AudioEffectParameterValue::Float(20.0)),
        (1, AudioEffectParameterValue::Integer(-99)),
    ]);
    let prepared = preset
        .prepare(&processors, RenderLimits::new(16, 2), 48_000, &memory)
        .unwrap();
    assert_eq!(prepared.effect().param(0), Some(AudioEffectParameterValue::Float(4.0)));
    assert_eq!(prepared.effect().param(1), Some(AudioEffectParameterValue::Integer(-4)));
}

#[test]
fn named_and_builtin_presets_round_trip_all_parameter_types() {
    let authored = acacia_audio_voice::voice::preset::AudioPreset {
        effects: vec![
            acacia_audio_effects::effects::AudioEffectConfig::Gain { gain_db: -3.0 }.into(),
            preset(vec![
                (0, AudioEffectParameterValue::Float(2.0)),
                (1, AudioEffectParameterValue::Integer(3)),
                (2, AudioEffectParameterValue::Boolean(true)),
                (3, AudioEffectParameterValue::Data(Cow::Owned(vec![2, 7]))),
            ]),
        ],
        ..Default::default()
    };
    let encoded = serde_json::to_vec(&authored).unwrap();
    let decoded: acacia_audio_voice::voice::preset::AudioPreset = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(decoded, authored);
    for effect in decoded.effects {
        effect.validate().unwrap();
    }
}

use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_device::AudioState;
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_effects::effects::AudioEffectParameterValue;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::processor::registry::AudioProcessorId;
use acacia_audio_voice::voice::modulation::AudioModulator;
use acacia_audio_voice::voice::modulation::{AudioModulationCombination, AudioModulationTarget};
use acacia_audio_voice::{voice::preset::AudioEffectPreset, voice::preset::EffectDefinition};
use acacia_benchmark_support::audio_processor_fixture as test_fixture;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::{borrow::Cow, sync::atomic::Ordering};

fn registered(audio: &AudioState) -> (AudioProcessorId, Arc<test_fixture::Counters>) {
    let counters = Arc::new(test_fixture::Counters::default());
    let parameters = test_fixture::parameters();
    let descriptor = test_fixture::descriptor(&counters, &parameters);
    // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
    let id = unsafe {
        audio
            .processors()
            .unwrap()
            .lock()
            .register_effect("event gain", &descriptor, &audio.memory())
    }
    .unwrap();
    (id, counters)
}

fn event() -> AudioEventDefinition {
    let mut definition = definition(Instrument::Single { clip: "tone".into() });
    definition.effects = vec![AudioEffectPreset {
        effect: EffectDefinition::Registered {
            processor: "event gain".into(),
        },
        parameters: Vec::new(),
        bypass: false,
    }];
    definition
}

fn level(output: &[f32], gain: f32) {
    let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * gain;
    assert!(
        output.iter().all(|value| (value - expected).abs() < 1e-5),
        "{output:?} != {expected}"
    );
}

#[test]
fn registered_event_values_retry_under_queue_pressure_and_survive_restart() {
    let mut h = Harness::new(1);
    let (_processor, counts) = registered(&h.audio);
    h.clip("tone", 48_000);
    let id = h.events.create(Arc::new(event())).unwrap();
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
    assert_eq!(
        h.events.effect_param(id, 0, 0).unwrap(),
        AudioEffectParameterValue::Float(1.0)
    );
    assert_eq!(
        h.events.effect_param(id, 0, 1).unwrap(),
        AudioEffectParameterValue::Integer(1)
    );
    assert_eq!(
        h.events.effect_param(id, 0, 2).unwrap(),
        AudioEffectParameterValue::Boolean(true)
    );
    assert_eq!(
        h.events.effect_param(id, 0, 3).unwrap(),
        AudioEffectParameterValue::Data(Cow::Borrowed(&[1]))
    );
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    level(&h.render(1), 1.0);
    h.events.set_effect_param(id, 0, 1, 3).unwrap();
    h.events.set_effect_param(id, 0, 2, false).unwrap();
    let mut data = [2, 7];
    h.events
        .set_effect_param(id, 0, 3, AudioEffectParameterValue::Data(Cow::Borrowed(&data)))
        .unwrap();
    data.fill(0);
    for gain in [3.0, 0.0, 0.0] {
        h.tick();
        assert_eq!(h.receiver.len(), 1);
        level(&h.render(1), gain);
    }
    h.events.set_effect_param(id, 0, 2, true).unwrap();
    h.tick();
    level(&h.render(1), 6.0);
    assert_eq!(
        h.events.effect_param(id, 0, 3).unwrap(),
        AudioEffectParameterValue::Data(Cow::Borrowed(&[2, 7]))
    );
    h.tick();
    assert!(h.receiver.is_empty());
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(240);
    h.tick();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    level(&h.render(1), 6.0);
    assert_eq!(counts.created.load(Ordering::Relaxed), 2);
}

#[test]
fn event_typed_edits_preserve_prior_values_on_schema_and_budget_rejection() {
    let mut h = Harness::new(8);
    let (_, counts) = registered(&h.audio);
    let id = h.events.create(Arc::new(event())).unwrap();
    let memory = h.audio.memory();
    let retained = memory.usage(None).reserved_bytes;
    for (index, value) in [
        (0, AudioEffectParameterValue::Integer(1)),
        (1, AudioEffectParameterValue::Float(1.0)),
        (2, AudioEffectParameterValue::Integer(0)),
        (3, AudioEffectParameterValue::Data(Cow::Borrowed(&[0; 9]))),
        (0, AudioEffectParameterValue::Float(f32::NAN)),
    ] {
        let before = h.events.effect_param(id, 0, index).unwrap().into_owned();
        let operations = measure_memory_operations(|| {
            assert!(h.events.set_effect_param(id, 0, index, value).is_err());
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(h.events.effect_param(id, 0, index).unwrap(), before);
        assert_eq!(memory.usage(None).reserved_bytes, retained);
    }
    memory.set_limit(None, retained).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            h.events
                .set_effect_param(id, 0, 3, AudioEffectParameterValue::Data(Cow::Borrowed(&[2, 7]))),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(
        h.events.effect_param(id, 0, 3).unwrap(),
        AudioEffectParameterValue::Data(Cow::Borrowed(&[1]))
    );
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
    memory.set_limit(None, u64::MAX).unwrap();
    h.events.set_effect_param(id, 0, 1, 99).unwrap();
    assert_eq!(
        h.events.effect_param(id, 0, 1).unwrap(),
        AudioEffectParameterValue::Integer(4)
    );
}

#[test]
fn registered_event_modulation_uses_registered_float_descriptors() {
    let mut h = Harness::new(8);
    let (_, counts) = registered(&h.audio);
    let mut definition = event();
    let modulator = AudioModulator::Random {
        min: 1.0,
        max: 1.0,
        rate_hz: 0.0,
        seed: 0,
        target: AudioModulationTarget::EffectParameter {
            slot: 0,
            parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Custom, 0),
            amount: 1.0,
        },
        combination: AudioModulationCombination::Add,
    };
    definition.modulators.push(modulator);
    let id = h.events.create(Arc::new(definition.clone())).unwrap();
    definition.modulators[0] = modulator.with_target(AudioModulationTarget::EffectParameter {
        slot: 0,
        parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Custom, 1),
        amount: 1.0,
    });
    assert!(h.events.create(Arc::new(definition)).is_err());
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
    h.clip("tone", 48_000);
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    level(&h.render(1), 2.0);
}

#[test]
fn event_voices_retain_the_factory_resolved_at_creation_after_reregistration() {
    for layered in [false, true] {
        let mut h = Harness::new(16);
        let (processor, original) = registered(&h.audio);
        h.clip("tone", 48_000);
        let mut definition = event();
        if layered {
            definition.instrument = Instrument::Layered {
                layers: vec![EventLayer {
                    clip: "tone".into(),
                    volume: 1.0,
                    playback_rate: 1.0,
                    ..Default::default()
                }],
            };
        }
        let definition = Arc::new(definition);
        let id = h.events.create(Arc::clone(&definition)).unwrap();
        let processors = h.audio.processors().unwrap().clone();
        drop(processors.lock().unregister(&mut h.audio, processor).unwrap());
        assert!(h.events.create(Arc::clone(&definition)).is_err());
        assert_eq!(original.released.load(Ordering::Relaxed), 0);
        let (_, replacement) = registered(&h.audio);
        h.events.set_effect_param(id, 0, 1, 3).unwrap();
        for expected_instances in 1..=2 {
            h.events.start(id, Quantization::Immediate).unwrap();
            h.tick();
            level(&h.render(1), 3.0);
            assert_eq!(original.created.load(Ordering::Relaxed), expected_instances);
            assert_eq!(replacement.created.load(Ordering::Relaxed), 0);
            h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
            h.tick();
            h.render(240);
            h.tick();
        }
        h.events.release(id).unwrap();
        h.tick();
        drop(h);
        assert_eq!(
            original.created.load(Ordering::Relaxed),
            original.destroyed.load(Ordering::Relaxed)
        );
        assert_eq!(original.released.load(Ordering::Relaxed), 1);
    }
}

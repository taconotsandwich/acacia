use super::*;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_get_effect_param;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_get_effect_param_bool;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_get_effect_param_count;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_get_effect_param_data;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_get_effect_param_info;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_get_effect_param_int;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_get_effect_param_name;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_release;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_set_effect_param_bool;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_set_effect_param_data;
#[cfg(feature = "ffi")]
use crate::ffi::event::acacia_audio_event_set_effect_param_int;
use acacia_audio_clock::Quantization;
use acacia_audio_device::AudioState;
use acacia_audio_effects::dsp::DspEffectKind;
use acacia_audio_effects::dsp::DspValue;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
#[cfg(feature = "ffi")]
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::processor::registry::AudioProcessorId;
use acacia_audio_voice::voice::modulation::ModulationTarget;
use acacia_audio_voice::voice::modulation::Modulator;
use acacia_audio_voice::voice::modulation::ModulatorSource;
use acacia_audio_voice::{voice::preset::EffectDefinition, voice::preset::EffectPreset};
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
            .register_dsp("event gain", &descriptor, &audio.memory())
    }
    .unwrap();
    (id, counters)
}

fn event() -> AudioEventDefinition {
    let mut definition = definition(Instrument::Single {
        clip: "tone".into(),
    });
    definition.effects = vec![EffectPreset {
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
        DspValue::Float(1.0)
    );
    assert_eq!(
        h.events.effect_param(id, 0, 1).unwrap(),
        DspValue::Integer(1)
    );
    assert_eq!(
        h.events.effect_param(id, 0, 2).unwrap(),
        DspValue::Boolean(true)
    );
    assert_eq!(
        h.events.effect_param(id, 0, 3).unwrap(),
        DspValue::Data(Cow::Borrowed(&[1]))
    );
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    level(&h.render(1), 1.0);
    h.events.set_effect_param(id, 0, 1, 3).unwrap();
    h.events.set_effect_param(id, 0, 2, false).unwrap();
    let mut data = [2, 7];
    h.events
        .set_effect_param(id, 0, 3, DspValue::Data(Cow::Borrowed(&data)))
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
        DspValue::Data(Cow::Borrowed(&[2, 7]))
    );
    h.tick();
    assert!(h.receiver.is_empty());
    h.events.stop(id, Fade::NONE).unwrap();
    h.tick();
    h.render(1);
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
        (0, DspValue::Integer(1)),
        (1, DspValue::Float(1.0)),
        (2, DspValue::Integer(0)),
        (3, DspValue::Data(Cow::Borrowed(&[0; 9]))),
        (0, DspValue::Float(f32::NAN)),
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
                .set_effect_param(id, 0, 3, DspValue::Data(Cow::Borrowed(&[2, 7]))),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(
        h.events.effect_param(id, 0, 3).unwrap(),
        DspValue::Data(Cow::Borrowed(&[1]))
    );
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
    memory.set_limit(None, u64::MAX).unwrap();
    h.events.set_effect_param(id, 0, 1, 99).unwrap();
    assert_eq!(
        h.events.effect_param(id, 0, 1).unwrap(),
        DspValue::Integer(4)
    );
}

#[test]
fn registered_event_modulation_uses_registered_float_descriptors() {
    let mut h = Harness::new(8);
    let (_, counts) = registered(&h.audio);
    let mut definition = event();
    let mut modulator = Modulator::effect_parameter(
        0,
        DspEffectKind::Custom,
        0,
        1.0,
        ModulatorSource::Random {
            min: 1.0,
            max: 1.0,
            rate_hz: 0.0,
            seed: 0,
        },
    );
    definition.modulators.push(modulator);
    let id = h.events.create(Arc::new(definition.clone())).unwrap();
    modulator.target = ModulationTarget::EffectParameter {
        slot: 0,
        kind: DspEffectKind::Custom,
        index: 1,
        amount: 1.0,
    };
    assert!(h.events.set_modulator(id, 0, Some(modulator)).is_err());
    definition.modulators[0] = modulator;
    assert!(h.events.create(Arc::new(definition)).is_err());
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
    h.clip("tone", 48_000);
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    level(&h.render(1), 2.0);
}

#[cfg(feature = "ffi")]
#[test]
fn typed_event_ffi_copies_data_and_preserves_destinations_on_rejection() {
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let (sender, _receiver) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(sender, &AudioConfig::default());
    let (_, _counts) = registered(&audio);
    let mut events = AudioEvents::new(&audio, 8, 1).unwrap();
    let id = events.create(Arc::new(event())).unwrap().0;
    let mut world = acacia_ecs::World::new();
    world.insert_resource(events);
    enter_world(&mut world, |_| typed_event_ffi(id)).expect("no world is bound");
}

/// Drives the typed event exports inside the bound world.
#[cfg(feature = "ffi")]
fn typed_event_ffi(id: u32) {
    use acacia_audio_device::ffi::types::FfiAudioDspParam;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::abi::Out;
    assert_eq!(acacia_audio_event_get_effect_param_count(id, 0), 4);
    assert_eq!(acacia_audio_event_get_effect_param_count(id, 8), -1);
    let mut descriptor = std::mem::MaybeUninit::<FfiAudioDspParam>::uninit();
    assert_eq!(
        acacia_audio_event_get_effect_param_info(id, 0, 1, Out::from(&mut descriptor)),
        StatusCode::Ok
    );
    // SAFETY: the export returned `Ok`, so it wrote the descriptor.
    assert_eq!(unsafe { descriptor.assume_init() }.kind, 1);
    assert_eq!(
        acacia_audio_event_get_effect_param_info(id, 0, 1, Out::null()),
        StatusCode::InvalidArgument
    );
    let mut text = [99; 8];
    // SAFETY: `text` is writable for the capacity passed with it.
    let required =
        unsafe { acacia_audio_event_get_effect_param_name(id, 0, 1, text.as_mut_ptr(), 4) };
    assert_eq!(required, 5);
    assert_eq!(text, [99; 8]);
    // SAFETY: `text` is writable for the capacity passed with it.
    let required =
        unsafe { acacia_audio_event_get_effect_param_name(id, 0, 1, text.as_mut_ptr(), 8) };
    assert_eq!(required, 5);
    assert_eq!(&text[..5], b"steps");
    let mut integer = 99;
    assert_eq!(
        acacia_audio_event_set_effect_param_int(id, 0, 1, 3),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_audio_event_get_effect_param_int(id, 0, 1, Out::from(&mut integer)),
        StatusCode::Ok
    );
    assert_eq!(integer, 3);
    assert_eq!(
        acacia_audio_event_get_effect_param_int(id, 0, 0, Out::from(&mut integer)),
        StatusCode::InvalidArgument
    );
    assert_eq!(integer, 3);
    assert!(acacia_audio_event_get_effect_param(id, 0, 1).is_nan());
    let mut boolean = 99;
    assert_eq!(
        acacia_audio_event_set_effect_param_bool(id, 0, 2, 0),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_audio_event_set_effect_param_bool(id, 0, 2, 2),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_event_get_effect_param_bool(id, 0, 2, Out::from(&mut boolean)),
        StatusCode::Ok
    );
    assert_eq!(boolean, 0);
    assert_eq!(
        acacia_audio_event_get_effect_param_bool(id, 0, 1, Out::from(&mut boolean)),
        StatusCode::InvalidArgument
    );
    assert_eq!(boolean, 0);
    let mut payload = [2, 7];
    // SAFETY: `payload` is readable for the length passed with it.
    let status = unsafe { acacia_audio_event_set_effect_param_data(id, 0, 3, payload.as_ptr(), 2) };
    assert_eq!(status, StatusCode::Ok);
    payload.fill(0);
    for (pointer, length) in [
        (std::ptr::null(), 1),
        (payload.as_ptr(), -1),
        (std::ptr::null(), 65_537),
    ] {
        // SAFETY: each pair is rejected before the pointer is read.
        let status = unsafe { acacia_audio_event_set_effect_param_data(id, 0, 3, pointer, length) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }
    let mut output = [99; 4];
    // SAFETY: a zero capacity queries the length without writing.
    let required =
        unsafe { acacia_audio_event_get_effect_param_data(id, 0, 3, 0, std::ptr::null_mut(), 0) };
    assert_eq!(required, 2);
    for (default, capacity, required, expected) in [
        (0, 1, 2, [99; 4]),
        (0, 4, 2, [2, 7, 99, 99]),
        (1, 4, 1, [1, 7, 99, 99]),
    ] {
        // SAFETY: `output` is writable for the capacity passed with it.
        let length = unsafe {
            acacia_audio_event_get_effect_param_data(
                id,
                0,
                3,
                default,
                output.as_mut_ptr(),
                capacity,
            )
        };
        assert_eq!(length, required);
        assert_eq!(output, expected);
    }
    for (index, default, capacity) in [(0, 0, 4), (3, 2, 4), (3, 0, -1)] {
        // SAFETY: `output` is writable for every non-negative capacity
        // passed with it; the negative one is rejected before any write.
        let length = unsafe {
            acacia_audio_event_get_effect_param_data(
                id,
                0,
                index,
                default,
                output.as_mut_ptr(),
                capacity,
            )
        };
        assert_eq!(length, -1);
        assert_eq!(output, [1, 7, 99, 99]);
    }
    // SAFETY: an empty payload is not read.
    let status = unsafe { acacia_audio_event_set_effect_param_data(id, 0, 3, std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::Ok);
    // SAFETY: `output` is writable for the capacity passed with it.
    let length =
        unsafe { acacia_audio_event_get_effect_param_data(id, 0, 3, 0, output.as_mut_ptr(), 4) };
    assert_eq!(length, 0);
    assert_eq!(output, [1, 7, 99, 99]);
    assert_eq!(acacia_audio_event_release(id), StatusCode::Ok);
    assert_eq!(
        acacia_audio_event_get_effect_param_int(id, 0, 1, Out::from(&mut integer)),
        StatusCode::InvalidArgument
    );
    assert_eq!(integer, 3);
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
        drop(
            processors
                .lock()
                .unregister(&mut h.audio, processor)
                .unwrap(),
        );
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
            h.events.stop(id, Fade::NONE).unwrap();
            h.tick();
            h.render(1);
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

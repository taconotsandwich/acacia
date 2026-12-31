use crate::AudioState;
use crate::source_graph::AudioSourceGraphDefinition;
use crate::source_graph::SourceGraphNodeKind;
use acacia_audio_core::AudioMemory;
use acacia_audio_effects::effects::AudioEffectParameterValue;
use acacia_audio_source_graph::AudioGraphSignal;
use acacia_audio_source_graph::AudioGraphValue;
use acacia_audio_voice::{voice::preset::AudioEffectPreset, voice::preset::EffectDefinition};

use super::*;
use crate::processor::AudioProcessors;
use acacia_audio_mixer::processor::registry::AudioProcessorId;
use acacia_benchmark_support::audio_processor_fixture as test_fixture;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::borrow::Cow;
use std::sync::atomic::Ordering;

fn registered() -> (
    AudioState,
    AudioProcessors,
    AudioProcessorId,
    Arc<test_fixture::Counters>,
) {
    let (audio, _mixer, _receiver) = engine();
    let processors = audio.processors().unwrap().clone();
    let counts = Arc::new(test_fixture::Counters::default());
    let parameters = test_fixture::parameters();
    let descriptor = test_fixture::descriptor(&counts, &parameters);
    // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
    let id = unsafe {
        processors
            .lock()
            .register_effect("graph gain", &descriptor, &audio.memory())
    }
    .unwrap();
    (audio, processors, id, counts)
}

fn definition() -> AudioSourceGraphDefinition {
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "tone".into(),
                channels: 1,
                looping: true,
                autoplay: true,
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Effect {
                effect: AudioEffectPreset {
                    effect: EffectDefinition::Registered {
                        processor: "graph gain".into(),
                    },
                    parameters: vec![(3, AudioEffectParameterValue::Data(Cow::Owned(vec![2, 7])))],
                    bypass: false,
                },
                channels: 1,
            },
        )
        .node(
            3,
            SourceGraphNodeKind::Constant {
                value: AudioGraphValue::Float(0.5),
            },
        )
        .node(
            4,
            SourceGraphNodeKind::Constant {
                value: AudioGraphValue::Integer(3),
            },
        )
        .node(
            5,
            SourceGraphNodeKind::Constant {
                value: AudioGraphValue::Boolean(true),
            },
        )
        .connect(pin(1, "audio"), pin(2, "audio"))
        .connect(pin(3, "out"), pin(2, "param_0"))
        .connect(pin(4, "out"), pin(2, "param_1"))
        .connect(pin(5, "out"), pin(2, "param_2"))
        .output("audio", pin(2, "audio"));
    graph
}

#[test]
fn prepared_graph_retains_registered_schema_and_factory_after_unregister() {
    let (mut audio, processors, id, counts) = registered();
    let definition = definition();
    let binary = definition.to_runtime_bytes().unwrap();
    assert_eq!(
        AudioSourceGraphDefinition::from_runtime_bytes(&binary).unwrap(),
        definition
    );
    let layout = definition.validate(Some(&processors)).unwrap();
    let pins = &layout.nodes[1].inputs;
    assert_eq!(
        pins.iter().map(|pin| pin.signal).collect::<Vec<_>>(),
        [
            AudioGraphSignal::Audio { channels: 1 },
            AudioGraphSignal::Float,
            AudioGraphSignal::Integer,
            AudioGraphSignal::Boolean,
        ]
    );
    assert!(pins.iter().all(|pin| pin.name != "param_3"));
    let memory = AudioMemory::default();
    let program = definition
        .prepare(&memory, Some(&processors), 48_000, options(0), |_| {
            Some(clip(&[0.25; 4], 1))
        })
        .unwrap();
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
    drop(processors.lock().unregister(&mut audio, id).unwrap());
    assert!(definition.validate(Some(&processors)).is_err());
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    let mut renderer = acacia_audio_mixer::graph_runtime::instantiate_source_graph(&program, None, &memory).unwrap();
    let mut output = [0.0; 8];
    let operations = measure_memory_operations(|| {
        for (frame, sample) in output.iter_mut().enumerate() {
            renderer.sample(frame as u64, 1.0, std::slice::from_mut(sample));
        }
    });
    assert_eq!(output, [0.75; 8]);
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(program);
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    drop(renderer);
    assert_eq!(counts.destroyed.load(Ordering::Relaxed), 1);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn graph_schema_and_admission_failures_never_create_a_registered_processor() {
    let (_audio, processors, _id, counts) = registered();
    let definition = definition();
    assert!(definition.validate(None).is_err());
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            definition.prepare(&memory, Some(&processors), 48_000, options(0), |_| {
                panic!("asset resolution before memory admission")
            }),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    for pin_name in ["param_1", "param_3", "param_63"] {
        let mut invalid = definition.clone();
        invalid.connections[1].to.pin = pin_name.into();
        invalid.connections.remove(2);
        assert!(invalid.validate(Some(&processors)).is_err());
        assert!(
            invalid
                .prepare(&memory, Some(&processors), 48_000, options(0), |_| {
                    Some(clip(&[0.25; 4], 1))
                })
                .is_err()
        );
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
}

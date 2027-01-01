use super::*;
use crate::{MixerCaptureDocument, RecordedGraph, RecordedGraphReplacement};
use acacia_audio_capture_api::AudioCommandRecord;
use acacia_audio_core::AudioMemory;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_source_graph::definition::{AudioSourceGraphDefinition, SourceGraphNodeKind};
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
use acacia_audio_source_graph::{AudioGraphPin, GraphInputApplication};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

type MixerSourceGraphDefinition = AudioSourceGraphDefinition<acacia_audio_source_graph::MixerHost>;

fn fixture() -> AudioCommandCaptureLog<MixerCaptureDocument> {
    let mut definition = MixerSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Oscillator {
                options: Default::default(),
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Input {
                name: "gain".into(),
                signal: AudioGraphSignal::Float,
                default: Some(AudioGraphValue::Float(1.0)),
            },
        )
        .node(3, SourceGraphNodeKind::Gain { channels: 1, gain: 1.0 })
        .connect(AudioGraphPin::new(1, "audio"), AudioGraphPin::new(3, "audio"))
        .connect(AudioGraphPin::new(2, "out"), AudioGraphPin::new(3, "gain"))
        .output("audio", AudioGraphPin::new(3, "audio"));
    AudioCommandCaptureLog {
        checkpoint: None,
        analyzer_observations: Vec::new(),
        stream_observations: Vec::new(),
        sample_rate: 48_000,
        start_dsp_sample: 0,
        runtime_generation: 0,
        config: Default::default(),
        status: Default::default(),
        render_blocks: Vec::new(),
        commands: vec![AudioCommandRecord {
            sequence: 0,
            submitted_dsp_sample: 0,
            disposition: AudioCommandDisposition::Dispatched,
            application: None,
            command: RecordedAudioCommand::GraphReplacement {
                replacement: Box::new(RecordedGraphReplacement {
                    voice_id: acacia_audio_core::AudioVoiceId::from_raw(0),
                    at: 0,
                    fade: Default::default(),
                    graph: RecordedGraph {
                        id: 9,
                        definition,
                        options: Default::default(),
                        sample_rate: 48_000,
                        clips: Default::default(),
                        clip_nodes: Vec::new(),
                        history: None,
                    },
                }),
            },
        }],
        graph_inputs: vec![RecordedGraphInput {
            sequence: 0,
            id: 7,
            graph_id: 9,
            input: 0,
            at: 3,
            value: Some(AudioGraphValue::Float(0.25)),
            submitted_dsp_sample: 0,
            disposition: GraphInputDisposition::Applied,
            application: Some(GraphInputApplication {
                sample_index: 5,
                dsp_sample: 5,
                order: 2,
            }),
        }],
    }
}

#[test]
fn replay_input_storage_follows_the_last_consumer_without_callback_allocations() {
    let log = fixture();
    let memory = AudioMemory::default();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut registry = None;
    let operations = measure_memory_operations(|| registry = Some(GraphReplayRegistry::new(&log, &memory).unwrap()));
    assert_eq!(
        memory.usage(None).reserved_bytes,
        operations.allocated_bytes - operations.deallocated_bytes
    );
    let mut registry = registry.unwrap();
    let mut inputs = registry.take(9).unwrap();
    assert!(registry.take(9).is_err());
    drop(registry);
    assert!(memory.usage(None).reserved_bytes > 0);
    assert!(
        inputs
            .contains_pending(7, 3, 0, Some(AudioGraphValue::Float(0.25)), 0)
            .unwrap()
    );
    let mut actual = None;
    let mut order = 2;
    let operations =
        measure_memory_operations(|| inputs.apply(5, 5, &mut order, |index, value| actual = Some((index, value))));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(actual, Some((0, Some(AudioGraphValue::Float(0.25)))));
    assert_eq!(order, 3);
    assert!(!inputs.failed());
    drop(inputs);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_input_preparation_refuses_without_leaking_partial_tables() {
    let log = fixture();
    let memory = AudioMemory::default();
    drop(GraphReplayRegistry::new(&log, &memory).unwrap());
    let peak = memory.usage(None).peak_bytes;
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    for limit in [0, peak - 1] {
        memory.set_limit(None, limit).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                GraphReplayRegistry::new(&log, &memory),
                Err(AudioError::MemoryBudget { .. })
            ))
        });
        assert_eq!(operations.allocated_bytes, operations.deallocated_bytes);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    memory.set_limit(None, peak).unwrap();
    drop(GraphReplayRegistry::new(&log, &memory).unwrap());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn invalid_replay_input_histories_release_preparation_storage() {
    let mut log = fixture();
    let memory = AudioMemory::default();
    let mut duplicate = log.graph_inputs[0].clone();
    duplicate.sequence = 1;
    log.graph_inputs.push(duplicate);
    assert!(GraphReplayRegistry::new(&log, &memory).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    log.graph_inputs.pop();
    log.graph_inputs[0].graph_id = 99;
    assert!(GraphReplayRegistry::new(&log, &memory).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

use super::*;
use crate::engine::replacement::GraphReplacementInternal;
use crate::engine::replacement::GraphVoiceInternal;
use crate::playback::SourceGraphInternal as _;
use crate::{AudioGraphPin, AudioSourceGraphOptions};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn program() -> crate::AudioSourceGraph {
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Oscillator {
                options: acacia_audio_voice::voice::oscillator::AudioOscillatorOptions::default(),
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Delay {
                signal: AudioGraphSignal::Audio { channels: 1 },
                frames: 7,
            },
        )
        .node(
            3,
            SourceGraphNodeKind::Input {
                name: "frequency".into(),
                signal: AudioGraphSignal::Float,
                default: Some(AudioGraphValue::Float(440.0)),
            },
        )
        .connect(AudioGraphPin::new(3, "out"), AudioGraphPin::new(1, "frequency"))
        .connect(AudioGraphPin::new(1, "audio"), AudioGraphPin::new(2, "in"))
        .output("audio", AudioGraphPin::new(2, "out"));
    graph
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            AudioSourceGraphOptions {
                control_capacity: 2,
                ..Default::default()
            },
            |_| None,
        )
        .unwrap()
}

#[test]
fn graph_instance_buffers_admit_before_allocation_and_release_partial_preparation() {
    let graph = program();
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            graph.instantiate(&memory, |_, _, _, _| unreachable!()),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let mut first = graph.instantiate(&memory, |_, _, _, _| unreachable!()).unwrap();
    let bytes = (size_of_val(&*first.nodes)
        + size_of_val(&*first.order)
        + size_of_val(&*first.delays)
        + size_of_val(&*first.values)
        + size_of_val(&*first.input_values)
        + size_of_val(&*first.input_signals)
        + first
            .nodes
            .iter()
            .map(|node| size_of_val(&*node.inputs) + size_of_val(&*node.outputs))
            .sum::<usize>()
        + 7 * size_of::<u32>()) as u64;
    let renderer_bytes = bytes;
    let bytes = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    assert!(bytes > renderer_bytes);
    for extra in [0, bytes - 1] {
        memory.set_limit(None, bytes + extra).unwrap();
        assert!(matches!(
            graph.instantiate(&memory, |_, _, _, _| unreachable!()),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, bytes);
    }
    memory.set_limit(None, 2 * bytes).unwrap();
    let mut second = graph.instantiate(&memory, |_, _, _, _| unreachable!()).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, 2 * bytes);
    let channels = first.channels();
    let mut expected = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
    let mut actual = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
    let operations = measure_memory_operations(|| {
        for sample in 0..128 {
            assert_eq!(
                first.sample(sample, 1.0, &mut expected[..channels]),
                second.sample(sample, 1.0, &mut actual[..channels])
            );
            assert_eq!(expected, actual);
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(first);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(second);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn captured_graph_assets_keep_their_budget_after_the_renderer_is_released() {
    let graph = program();
    let memory = AudioMemory::default();
    let renderer = graph.instantiate(&memory, |_, _, _, _| unreachable!()).unwrap();
    let denied = AudioMemory::default();
    denied.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            GraphAssets::new(&renderer.program, &renderer.nodes, &denied),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let captured = Arc::clone(&renderer.recording_assets);
    let total = memory.usage(None).reserved_bytes;
    drop(renderer);
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > 0 && retained < total);
    let consumer = Arc::clone(&captured);
    drop(captured);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(consumer.sample_bytes, Some(0));
    drop(consumer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn graph_voice_and_replacement_boxes_refuse_before_allocation_and_release_preparation() {
    use replacement::{GraphReplacement, GraphVoice, ReplacementStatus};
    let graph = program();
    let memory = AudioMemory::default();
    for (voice, extra) in [
        (true, size_of::<GraphVoice>() - 1),
        (false, size_of::<GraphReplacement>() - 1),
        (
            false,
            size_of::<GraphReplacement>() + acacia_audio_core::memory::arc_storage_bytes::<ReplacementStatus>() - 1,
        ),
    ] {
        memory.set_limit(None, u64::MAX).unwrap();
        let renderer = graph.instantiate(&memory, |_, _, _, _| unreachable!()).unwrap();
        let retained = memory.usage(None).reserved_bytes;
        memory.set_limit(None, retained + extra as u64).unwrap();
        let operations = measure_memory_operations(|| {
            if voice {
                assert!(matches!(
                    GraphVoice::new(renderer),
                    Err(AudioError::MemoryBudget { .. })
                ));
            } else {
                assert!(matches!(
                    GraphReplacement::new(renderer, 0, acacia_audio_clock::AudioFade::IMMEDIATE),
                    Err(AudioError::MemoryBudget { .. })
                ));
            }
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    memory.set_limit(None, u64::MAX).unwrap();
    let renderer = graph.instantiate(&memory, |_, _, _, _| unreachable!()).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    let voice = GraphVoice::new(renderer).unwrap();
    assert_eq!(
        memory.usage(None).reserved_bytes,
        retained + size_of::<GraphVoice>() as u64
    );
    drop(voice);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn graph_replacement_status_budget_follows_the_final_control_or_playback_owner() {
    use replacement::{GraphReplacement, ReplacementStatus};
    use std::sync::atomic::Ordering;
    let graph = program();
    let memory = AudioMemory::default();
    let status_bytes = acacia_audio_core::memory::arc_storage_bytes::<ReplacementStatus>() as u64;
    for drop_control_first in [false, true] {
        let renderer = graph.instantiate(&memory, |_, _, _, _| unreachable!()).unwrap();
        let retained = memory.usage(None).reserved_bytes;
        let replacement = GraphReplacement::new(renderer, 17, acacia_audio_clock::AudioFade::IMMEDIATE).unwrap();
        assert_eq!(
            memory.usage(None).reserved_bytes,
            retained + size_of::<GraphReplacement>() as u64 + status_bytes
        );
        let control = Arc::clone(&replacement.status);
        assert_eq!(
            control.value.load(Ordering::Acquire),
            crate::AudioGraphReplacementState::Pending as u8
        );
        if drop_control_first {
            drop(control);
            assert_eq!(
                memory.usage(None).reserved_bytes,
                retained + size_of::<GraphReplacement>() as u64 + status_bytes
            );
            drop(replacement);
        } else {
            drop(replacement);
            assert_eq!(memory.usage(None).reserved_bytes, status_bytes);
            assert_eq!(
                control.value.load(Ordering::Acquire),
                crate::AudioGraphReplacementState::Rejected as u8
            );
            drop(control);
        }
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

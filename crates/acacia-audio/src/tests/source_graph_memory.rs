use super::*;
use crate::test_allocation::measure_memory_operations;
use crate::{AudioError, AudioMemory, AudioMemoryCategory, GraphPin, SourceGraphOptions};

fn program() -> crate::SourceGraph {
    let mut graph = SourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Oscillator {
                options: crate::OscillatorOptions::default(),
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Delay {
                signal: GraphSignal::Audio { channels: 1 },
                frames: 7,
            },
        )
        .node(
            3,
            SourceGraphNodeKind::Input {
                name: "frequency".into(),
                signal: GraphSignal::Float,
                default: Some(GraphValue::Float(440.0)),
            },
        )
        .connect(GraphPin::new(3, "out"), GraphPin::new(1, "frequency"))
        .connect(GraphPin::new(1, "audio"), GraphPin::new(2, "in"))
        .output("audio", GraphPin::new(2, "out"));
    graph
        .prepare(
            48_000,
            SourceGraphOptions {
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
            graph.0.instantiate(None, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let mut first = graph.0.instantiate(None, &memory).unwrap();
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
            graph.0.instantiate(None, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, bytes);
    }
    memory.set_limit(None, 2 * bytes).unwrap();
    let mut second = graph.0.instantiate(None, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, 2 * bytes);
    let operations = measure_memory_operations(|| {
        for sample in 0..128 {
            assert_eq!(first.sample(sample, 1.0), second.sample(sample, 1.0));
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
    let renderer = graph.0.instantiate(None, &memory).unwrap();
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

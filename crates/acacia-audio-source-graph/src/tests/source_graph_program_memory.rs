use super::*;
use crate::{GraphPin, SourceGraphOptions};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn oscillator() -> SourceGraphNodeKind {
    SourceGraphNodeKind::Oscillator {
        options: Default::default(),
    }
}

fn definition(nodes: u32) -> SourceGraphDefinition {
    let mut graph = SourceGraphDefinition::default();
    for id in 0..nodes {
        graph.node(id, oscillator());
    }
    graph.output("audio", GraphPin::new(0, "audio"));
    graph
}

#[test]
fn program_budget_refuses_before_validation_allocation_or_asset_resolution() {
    let mut graph = definition(12);
    graph.node(
        12,
        SourceGraphNodeKind::Clip {
            clip: "unresolved".into(),
            channels: 1,
            looping: false,
            autoplay: true,
        },
    );
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        let memory = AudioMemory::default();
        memory.set_limit(category, 0).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                graph.prepare(
                    &memory,
                    None,
                    48_000,
                    SourceGraphOptions::default(),
                    |_| panic!("asset lookup before admission")
                ),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        assert_eq!(memory.usage(None).rejected_allocations, 1);
    }
}

fn measure_program(graph: &SourceGraphDefinition, clip: &Arc<AudioClip>) {
    let memory = AudioMemory::default();
    // Initialize the owner's platform mutexes before measuring graph storage.
    memory.usage(None);
    let mut program = None;
    let operations = measure_memory_operations(|| {
        program = Some(
            graph
                .prepare(&memory, None, 48_000, SourceGraphOptions::default(), |_| {
                    Some(Arc::clone(clip))
                })
                .unwrap(),
        );
    });
    let usage = memory.usage(None);
    assert!(
        usage.reserved_bytes >= operations.allocated_bytes - operations.deallocated_bytes,
        "retained allocation {operations:?}, admitted {usage:?}"
    );
    assert!(
        usage.peak_bytes >= operations.peak_live_bytes,
        "preparation allocation {operations:?}, admitted {usage:?}"
    );
    assert!(usage.peak_bytes > usage.reserved_bytes);
    let mut clone = None;
    let operations = measure_memory_operations(|| clone = program.clone());
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(program);
    assert_eq!(memory.usage(None).reserved_bytes, usage.reserved_bytes);
    drop(clone);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn program_budget_covers_sparse_dense_and_maximum_name_storage() {
    let clip = Arc::new(AudioClip::buffered(
        vec![0.25; 16].into(),
        48_000,
        1,
        16,
        16.0 / 48_000.0,
    ));
    for count in [1, 11, 12, 61, 128, 512] {
        measure_program(&definition(count), &clip);
    }
    let mut dense = definition(64);
    for id in 64..128 {
        dense.node(
            id,
            SourceGraphNodeKind::Mix {
                channels: 1,
                inputs: 64,
            },
        );
        for input in 0..64 {
            dense.connect(
                GraphPin::new(input, "audio"),
                GraphPin::new(id, format!("in_{input}")),
            );
        }
    }
    dense.outputs[0].source = GraphPin::new(127, "audio");
    measure_program(&dense, &clip);
    let mut named = SourceGraphDefinition::default();
    for id in 0..448 {
        named.node(
            id,
            SourceGraphNodeKind::Clip {
                clip: format!("{id:04}{}", "x".repeat(4092)),
                channels: 1,
                looping: false,
                autoplay: true,
            },
        );
    }
    for id in 448..512 {
        named.node(
            id,
            SourceGraphNodeKind::Input {
                name: format!("{id:04}{}", "y".repeat(124)),
                signal: GraphSignal::Float,
                default: Some(GraphValue::Float(1.0)),
            },
        );
    }
    for id in 0..64 {
        named.output(
            format!("{id:04}{}", "z".repeat(124)),
            GraphPin::new(id, "audio"),
        );
    }
    named.outputs[0].name = "audio".into();
    measure_program(&named, &clip);
}

#[test]
fn program_budget_covers_effect_recipes_pins_and_impulse_references() {
    let clip = Arc::new(AudioClip::buffered(
        vec![0.25; 16].into(),
        48_000,
        1,
        16,
        16.0 / 48_000.0,
    ));
    let mut graph = definition(1);
    for id in 1..512 {
        let effect = acacia_audio_voice::voice::preset::EffectPreset {
            effect: acacia_audio_effects::DspEffectConfig::Gain { gain_db: -3.0 }.into(),
            parameters: vec![(0, 0.5.into()); 64],
            bypass: false,
        };
        graph.node(
            id,
            SourceGraphNodeKind::Effect {
                effect,
                channels: 1,
            },
        );
        graph.connect(GraphPin::new(id - 1, "audio"), GraphPin::new(id, "audio"));
    }
    graph.outputs[0].source = GraphPin::new(511, "audio");
    measure_program(&graph, &clip);
    #[cfg(feature = "convolution")]
    {
        graph.nodes[1].kind = SourceGraphNodeKind::Effect {
            effect: acacia_audio_effects::DspEffectConfig::ConvolutionReverb {
                ir: "i".repeat(4096),
                mix: 0.5,
                gain_db: 0.0,
            }
            .into(),
            channels: 1,
        };
        measure_program(&graph, &clip);
    }
}

#[test]
fn program_owner_survives_renderers_captures_and_separate_runtime_budgets() {
    let definition = definition(1);
    let owner = AudioMemory::default();
    let runtime = AudioMemory::default();
    let graph = definition
        .prepare(&owner, None, 48_000, SourceGraphOptions::default(), |_| {
            None
        })
        .unwrap();
    let bytes = owner.usage(None).reserved_bytes;
    let renderer = graph
        .instantiate(&runtime, |_, _, _, _| unreachable!())
        .unwrap();
    let capture = Arc::clone(&renderer.recording_assets);
    drop(graph);
    assert_eq!(owner.usage(None).reserved_bytes, bytes);
    drop(renderer);
    assert_eq!(owner.usage(None).reserved_bytes, bytes);
    assert!(runtime.usage(None).reserved_bytes > 0);
    drop(capture);
    assert_eq!(owner.usage(None).reserved_bytes, 0);
    assert_eq!(runtime.usage(None).reserved_bytes, 0);
}

#[test]
fn failed_program_preparation_releases_headroom_and_keeps_existing_programs() {
    let mut definition = definition(12);
    let memory = AudioMemory::default();
    let graph = definition
        .prepare(&memory, None, 48_000, SourceGraphOptions::default(), |_| {
            None
        })
        .unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    memory.set_limit(None, bytes).unwrap();
    assert!(matches!(
        definition.prepare(&memory, None, 48_000, SourceGraphOptions::default(), |_| {
            None
        }),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    memory.set_limit(None, u64::MAX).unwrap();
    definition.outputs[0].source.pin = "missing".into();
    assert!(matches!(
        definition.prepare(&memory, None, 48_000, SourceGraphOptions::default(), |_| {
            None
        }),
        Err(AudioError::InvalidGraph(_))
    ));
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    let other = AudioMemory::default();
    let mut renderer = graph
        .instantiate(&other, |_, _, _, _| unreachable!())
        .unwrap();
    assert!(
        renderer
            .sample(1, 1.0)
            .0
            .iter()
            .all(|sample| sample.is_finite())
    );
    drop(renderer);
    drop(graph);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

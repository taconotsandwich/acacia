//! The graph's machinery around a modal bank: allocation, its memory budget,
//! replacement, snapshots, and what validation refuses.

use crate::source_graph::AudioSourceGraphDefinition;
use crate::source_graph::SourceGraphNodeKind;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_source_graph::AudioGraphReplacementState;
use acacia_audio_source_graph::AudioGraphSignal;
use acacia_audio_source_graph::AudioSourceGraph;
use acacia_audio_source_graph::AudioSourceGraphOptions;

use super::*;
use acacia_audio_source_graph::MAX_MODAL_MODES;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn striking_and_rendering_allocate_nothing() {
    let graph = struck_at_start(authored(&AUTHORED));
    let graph = prepared(&graph, 0.1);
    let mut renderer =
        acacia_audio_mixer::graph_runtime::instantiate_source_graph(&graph, None, &AudioMemory::default()).unwrap();
    let operations = measure_memory_operations(|| {
        for frame in 0..4_800 {
            renderer.sample(
                frame,
                if frame < 2_400 { 1.0 } else { 1.5 },
                &mut [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS],
            );
        }
        renderer.begin_tail();
        for frame in 4_800..9_600 {
            renderer.sample(frame, 1.0, &mut [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));

    let graph = prepared(&struck_by_inputs(authored(&AUTHORED)), 0.0);
    let (mut audio, mut mixer, rx) = engine();
    let voice = audio.play(&graph, &AudioPlayOptions::default()).unwrap();
    audio.trigger_graph(voice, "strike", 100).unwrap();
    audio.trigger_graph(voice, "strike", 2_000).unwrap();
    apply(&mut mixer, &rx);
    let mut output = vec![0.0; 4_800];
    let operations = measure_memory_operations(|| mix(&mut mixer, &mut output, 64));
    assert!(output.iter().any(|sample| sample.abs() > 0.05));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
}

#[test]
fn preparation_charges_the_modes_and_refuses_over_budget_before_building() {
    let reserved = |count: usize| {
        let modes = vec![AUTHORED[0]; count];
        let memory = AudioMemory::default();
        let graph = struck_at_start(authored(&modes))
            .prepare(&memory, None, SAMPLE_RATE, AudioSourceGraphOptions::default(), |_| None)
            .unwrap();
        (memory.usage(None).reserved_bytes, graph)
    };
    let (few, _few) = reserved(1);
    let (many, _many) = reserved(MAX_MODAL_MODES);
    let authored_copies = 2 * (MAX_MODAL_MODES as u64 - 1) * size_of::<ModalMode>() as u64;
    assert!(many >= few + authored_copies, "{many} against {few}");

    let denied = AudioMemory::default();
    denied.set_limit(None, 0).unwrap();
    assert!(matches!(
        Modal::new(&authored(&AUTHORED), SAMPLE_RATE, &denied),
        Err(AudioError::MemoryBudget { .. })
    ));
    let memory = AudioMemory::default();
    let bank = Modal::new(&authored(&AUTHORED), SAMPLE_RATE, &memory).unwrap();
    assert!(memory.usage(None).reserved_bytes > 0);
    drop(bank);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn a_graph_holding_a_bank_is_replaced_on_its_exact_sample() {
    let old = prepared(&struck_at_start(one_mode(500.0, 1.0, 0.5)), 0.0);
    let new = prepared(&struck_at_start(one_mode(900.0, 1.0, 0.5)), 0.0);
    let alone = |graph: &AudioSourceGraph| {
        let (mut audio, mut mixer, rx) = engine();
        audio.play(graph, &AudioPlayOptions::default()).unwrap();
        apply(&mut mixer, &rx);
        let mut output = vec![0.0; 4_000];
        mix(&mut mixer, &mut output, 64);
        output
    };

    let (mut audio, mut mixer, rx) = engine();
    let voice = audio.play(&old, &AudioPlayOptions::default()).unwrap();
    audio.replace_graph(voice, &new, 1_000, AudioFade::IMMEDIATE).unwrap();
    apply(&mut mixer, &rx);
    let mut output = vec![0.0; 4_000];
    let operations = measure_memory_operations(|| mix(&mut mixer, &mut output, 64));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));

    assert_eq!(
        audio.graph_replacement_state(voice).unwrap(),
        AudioGraphReplacementState::Complete
    );
    assert_eq!(&output[..1_000], &alone(&old)[..1_000]);
    assert_eq!(&output[1_000..], &alone(&new)[..3_000]);
}

#[test]
fn a_snapshot_resumes_the_same_samples_mid_ring_through_a_retrigger() {
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Modal {
                options: authored(&AUTHORED),
            },
        )
        .node(2, SourceGraphNodeKind::Interval { seconds: 0.05 })
        .connect(pin(2, "out"), pin(1, "strike"))
        .output("audio", pin(1, "audio"));
    let source = prepared(&definition, 0.05);
    let mut original =
        acacia_audio_mixer::graph_runtime::instantiate_source_graph(&source, None, &AudioMemory::default()).unwrap();
    for frame in 0..3_711 {
        original.sample(frame, 0.791, &mut [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
    }
    let size = original.snapshot_size().unwrap();
    let mut bytes = vec![0; size];
    let mut writer = std::io::Cursor::new(bytes.as_mut_slice());
    let operations = measure_memory_operations(|| {
        assert_eq!(original.snapshot_size().unwrap(), size);
        assert_eq!(original.write_snapshot(&mut writer).unwrap(), size);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));

    let mut restored =
        acacia_audio_mixer::graph_runtime::instantiate_source_graph(&source, None, &AudioMemory::default()).unwrap();
    restored.load_snapshot(&bytes).unwrap();
    for frame in 3_711..12_000 {
        if frame == 10_000 {
            original.begin_tail();
            restored.begin_tail();
        }
        let rate = if frame < 7_000 { 1.319 } else { 0.713 };
        let mut expected = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
        let mut actual = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
        let expected_end = original.sample(frame, rate, &mut expected);
        let actual_end = restored.sample(frame, rate, &mut actual);
        assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits), "frame {frame}");
        assert_eq!(actual_end, expected_end);
    }
    let mut trailing = bytes.clone();
    trailing.push(0);
    for invalid in [&bytes[..bytes.len() - 1], &[], &trailing] {
        assert!(
            acacia_audio_mixer::graph_runtime::instantiate_source_graph(&source, None, &AudioMemory::default())
                .unwrap()
                .load_snapshot(invalid)
                .is_err()
        );
    }
}

#[test]
fn restore_refuses_state_the_bank_could_not_hold() {
    let memory = AudioMemory::default();
    let mut bank = Modal::new(&authored(&AUTHORED[..2]), SAMPLE_RATE, &memory).unwrap();
    bank.strike(1.0);
    bank.sample(1.0);
    let good = bank.states().to_vec();
    let bad = ModeState { re: f64::NAN, im: 0.0 };
    assert!(bank.restore(&good[..1], true).is_err());
    assert!(bank.restore(&[good[0], bad], true).is_err());
    assert_eq!(bank.states(), good);
    assert_eq!(bank.restore(&good, true), Ok(()));
}

#[test]
fn options_out_of_range_are_refused_and_the_pins_are_the_documented_ones() {
    let bad_mode = |frequency, decay, gain| one_mode(frequency, decay, gain);
    let cases = [
        bad_mode(0.0, 1.0, 1.0),
        bad_mode(f32::NAN, 1.0, 1.0),
        bad_mode(100.0, 0.0, 1.0),
        bad_mode(100.0, f32::INFINITY, 1.0),
        bad_mode(100.0, 1.0, -0.5),
        bad_mode(100.0, 1.0, 1.5),
        authored(&vec![AUTHORED[0]; MAX_MODAL_MODES + 1]),
        ModalOptions {
            fundamental_hz: 0.0,
            ..Default::default()
        },
    ];
    for options in cases {
        let graph = struck_at_start(options.clone());
        assert!(
            matches!(
                graph.prepare(
                    &AudioMemory::default(),
                    None,
                    SAMPLE_RATE,
                    AudioSourceGraphOptions::default(),
                    |_| None,
                ),
                Err(AudioError::InvalidGraph(_))
            ),
            "{options:?} was accepted"
        );
    }
    let kind = SourceGraphNodeKind::Modal {
        options: ModalOptions::default(),
    };
    let names = |pins: Vec<acacia_audio_source_graph::AudioGraphNodePin>| {
        pins.into_iter()
            .map(|pin| (pin.name, pin.signal, pin.required))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(kind.input_pins(None).unwrap()),
        [
            ("strike".to_string(), AudioGraphSignal::Trigger, true),
            ("velocity".to_string(), AudioGraphSignal::Float, false),
        ]
    );
    assert_eq!(
        names(kind.output_pins()),
        [
            ("audio".to_string(), AudioGraphSignal::Audio { channels: 1 }, false),
            ("finished".to_string(), AudioGraphSignal::Trigger, false),
        ]
    );
}

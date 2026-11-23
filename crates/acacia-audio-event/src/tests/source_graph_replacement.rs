use acacia_audio_device::AudioState;
use acacia_audio_device::source_graph::SourceGraphDefinition;
use acacia_audio_device::source_graph::SourceGraphNodeKind;
use acacia_audio_mixer::config::AudioConfig;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::source_graph::GraphReplacementState;
use acacia_audio_mixer::source_graph::GraphSignal;
use acacia_audio_mixer::source_graph::GraphValue;
use acacia_audio_mixer::source_graph::SourceGraph;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_mixer::voice::monitor::PlaybackState;

use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;

fn constant(value: f32, tail: u32, name: &str) -> SourceGraph {
    let mut graph = SourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "sample".into(),
                channels: 1,
                looping: true,
                autoplay: true,
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Input {
                name: name.into(),
                signal: GraphSignal::Float,
                default: Some(GraphValue::Float(1.0)),
            },
        )
        .node(
            3,
            SourceGraphNodeKind::Gain {
                channels: 1,
                gain: 1.0,
            },
        )
        .connect(pin(1, "audio"), pin(3, "audio"))
        .connect(pin(2, "out"), pin(3, "gain"))
        .output("audio", pin(3, "audio"));
    graph
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            options(tail),
            |_| Some(clip(&[value; 16], 1)),
        )
        .unwrap()
}

#[test]
fn graph_replacement_crossfades_at_exact_samples_and_defers_old_tail_reclamation() {
    let old = constant(0.25, 3, "old");
    let new = constant(0.75, 0, "new");
    let (mut audio, mut mixer, rx) = engine();
    let voice = audio.play(&old, &PlayOptions::default()).unwrap();
    audio
        .replace_graph(voice, &new, 3, Fade::linear(0.00009))
        .unwrap();
    assert_eq!(
        audio.graph_replacement_state(voice).unwrap(),
        GraphReplacementState::Pending
    );
    assert!(audio.replace_graph(voice, &old, 0, Fade::NONE).is_err());
    assert!(
        audio
            .set_graph_value(voice, "old", GraphValue::Float(0.0), 0)
            .is_err()
    );
    audio
        .set_graph_value(voice, "new", GraphValue::Float(0.5), 8)
        .unwrap();
    let mut opening = [0.0; 8];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        render(&mut mixer, &mut opening);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(opening, [0.25, 0.25, 0.25, 0.375, 0.5, 0.625, 0.75, 0.75]);
    assert_eq!(
        audio.graph_replacement_state(voice).unwrap(),
        GraphReplacementState::Active
    );
    assert_eq!(mixer.drain_reclaims(), 0);
    let mut ending = [0.0; 2];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        render(&mut mixer, &mut ending)
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(ending, [0.375; 2]);
    assert_eq!(
        audio.graph_replacement_state(voice).unwrap(),
        GraphReplacementState::Complete
    );
    assert_eq!(mixer.drain_reclaims(), 1);
    audio.replace_graph(voice, &old, 0, Fade::NONE).unwrap();
    apply(&mut mixer, &rx);
    render(&mut mixer, &mut ending);
    assert_eq!(ending, [0.25; 2]);
}

#[test]
fn rejected_preparation_and_full_command_queue_preserve_the_current_graph() {
    let old = constant(0.25, 0, "old");
    let new = constant(0.75, 0, "new");
    let config = AudioConfig {
        mix_layout: Some(acacia_audio_core::SpeakerLayout::mono()),
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = MixerEngine::new_from_config(&config);
    let voice = audio.play(&old, &PlayOptions::default()).unwrap();
    assert!(matches!(
        audio.replace_graph(voice, &new, 0, Fade::NONE),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(
        audio.graph_replacement_state(voice).unwrap(),
        GraphReplacementState::Idle
    );
    assert!(
        audio
            .replace_graph(voice, &new, 0, Fade::linear(f32::NAN))
            .is_err()
    );
    audio
        .set_graph_value(voice, "old", GraphValue::Float(0.5), 0)
        .unwrap();
    apply(&mut mixer, &rx);
    let mut output = [0.0; 4];
    render(&mut mixer, &mut output);
    assert_eq!(output, [0.125; 4]);
}

#[test]
fn paused_graph_holds_replacement_until_resume_and_rejection_restores_old_controls() {
    let old = constant(0.25, 0, "old");
    let new = constant(0.75, 0, "new");
    let (mut audio, mut mixer, rx) = engine();
    let voice = audio.play(&old, &PlayOptions::default()).unwrap();
    audio.pause(voice).unwrap();
    audio.replace_graph(voice, &new, 2, Fade::NONE).unwrap();
    apply(&mut mixer, &rx);
    let mut output = [0.0; 4];
    render(&mut mixer, &mut output);
    assert_eq!(output, [0.0; 4]);
    assert_eq!(
        audio.graph_replacement_state(voice).unwrap(),
        GraphReplacementState::Pending
    );
    audio.resume(voice).unwrap();
    apply(&mut mixer, &rx);
    render(&mut mixer, &mut output);
    assert_eq!(output, [0.75; 4]);
    assert_eq!(
        audio.graph_replacement_state(voice).unwrap(),
        GraphReplacementState::Complete
    );
    audio.replace_graph(voice, &old, 0, Fade::NONE).unwrap();
    let rejected = rx.recv().unwrap();
    rejected.report_retired(PlaybackState::Rejected, 8);
    drop(rejected);
    assert_eq!(
        audio.graph_replacement_state(voice).unwrap(),
        GraphReplacementState::Rejected
    );
    audio
        .set_graph_value(voice, "new", GraphValue::Float(0.5), 0)
        .unwrap();
    render(&mut mixer, &mut output);
    assert_eq!(output, [0.375; 4]);
}

#[test]
fn replacement_output_is_independent_of_callback_partition() {
    let mut expected = Vec::new();
    for size in [16, 1, 3, 7] {
        let (mut audio, mut mixer, rx) = engine();
        let voice = audio
            .play(&constant(0.25, 3, "old"), &PlayOptions::default())
            .unwrap();
        audio
            .replace_graph(voice, &constant(0.75, 0, "new"), 3, Fade::s_curve(0.00009))
            .unwrap();
        apply(&mut mixer, &rx);
        let mut output = [0.0; 16];
        for block in output.chunks_mut(size) {
            render(&mut mixer, block);
        }
        assert_eq!(
            audio.graph_replacement_state(voice).unwrap(),
            GraphReplacementState::Complete
        );
        if expected.is_empty() {
            expected = output.to_vec();
        } else {
            assert_eq!(output.as_slice(), expected);
        }
    }
}

#[test]
fn replacement_rejects_different_channel_and_clock_formats_before_changing_controls() {
    let (mut audio, mut mixer, rx) = engine();
    let voice = audio
        .play(&constant(0.25, 0, "old"), &PlayOptions::default())
        .unwrap();
    for (rate, channels) in [(44_100, 1), (48_000, 2)] {
        let mut definition = SourceGraphDefinition::default();
        definition
            .node(
                1,
                SourceGraphNodeKind::Clip {
                    clip: "sample".into(),
                    channels,
                    looping: true,
                    autoplay: true,
                },
            )
            .output("audio", pin(1, "audio"));
        let graph = definition
            .prepare(
                &acacia_audio_core::AudioMemory::default(),
                None,
                rate,
                options(0),
                |_| Some(clip(&[0.75; 16], channels)),
            )
            .unwrap();
        assert!(audio.replace_graph(voice, &graph, 0, Fade::NONE).is_err());
        assert_eq!(
            audio.graph_replacement_state(voice).unwrap(),
            GraphReplacementState::Idle
        );
    }
    audio
        .set_graph_value(voice, "old", GraphValue::Float(0.5), 0)
        .unwrap();
    apply(&mut mixer, &rx);
    let mut output = [0.0; 4];
    render(&mut mixer, &mut output);
    assert_eq!(output, [0.125; 4]);
}

#[test]
fn replacement_preserves_an_already_released_voice() {
    let (mut audio, mut mixer, rx) = engine();
    let voice = audio
        .play(&constant(0.25, 0, "old"), &PlayOptions::default())
        .unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    audio.key_off(voice).unwrap();
    audio
        .replace_graph(voice, &constant(0.75, 0, "new"), 1, Fade::NONE)
        .unwrap();
    apply(&mut mixer, &rx);
    let mut output = [0.0; 4];
    render(&mut mixer, &mut output);
    assert_eq!(output, [0.0; 4]);
    assert!(monitor.read().state.is_terminal());
}

#[test]
fn graph_budget_refusal_preserves_playback_and_releases_replacement_after_reclamation() {
    let old = constant(0.25, 3, "old");
    let new = constant(0.75, 0, "new");
    let (mut audio, mut mixer, rx) = engine();
    let voice = audio.play(&old, &PlayOptions::default()).unwrap();
    apply(&mut mixer, &rx);
    let memory = audio.memory();
    memory.admit(new.0.clips()).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    assert!(matches!(
        audio.replace_graph(voice, &new, 4, Fade::NONE),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(
        audio.graph_replacement_state(voice).unwrap(),
        GraphReplacementState::Idle
    );
    assert!(rx.is_empty());
    audio
        .set_graph_value(voice, "old", GraphValue::Float(0.5), 2)
        .unwrap();
    let mut opening = [0.0; 4];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        render(&mut mixer, &mut opening);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(opening, [0.25, 0.25, 0.125, 0.125]);
    memory.set_limit(None, u64::MAX).unwrap();
    audio.replace_graph(voice, &new, 4, Fade::NONE).unwrap();
    let overlap = memory.usage(None).reserved_bytes;
    assert!(overlap > retained);
    let mut ending = [0.0; 4];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        render(&mut mixer, &mut ending);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(ending, [0.75; 4]);
    assert_eq!(
        audio.graph_replacement_state(voice).unwrap(),
        GraphReplacementState::Complete
    );
    assert_eq!(memory.usage(None).reserved_bytes, overlap);
    assert_eq!(mixer.drain_reclaims(), 1);
    assert!(memory.usage(None).reserved_bytes < overlap);
}

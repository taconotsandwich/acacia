use acacia_audio_clock::Fade;
use acacia_audio_core::{AudioError, clip::AudioClip};

use acacia_audio_device::{
    AudioState, source_graph::SourceGraphDefinition, source_graph::SourceGraphNodeKind,
};
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioConfig, source_graph::GraphPin, source_graph::GraphSignal,
    source_graph::GraphValue, source_graph::SourceGraphOptions, state::options::PlayOptions,
};
use acacia_audio_voice::voice::oscillator::OscillatorOptions;
use std::sync::Arc;

#[path = "source_graph_registered.rs"]
mod registered;

#[path = "source_graph_processors.rs"]
mod processors;

#[path = "source_graph_timing.rs"]
mod timing;

#[path = "source_graph_replacement.rs"]
mod replacement;

#[path = "source_graph_wide.rs"]
mod wide;

#[path = "source_graph_cost.rs"]
mod cost;

fn pin(node: u32, name: &str) -> GraphPin {
    GraphPin::new(node, name)
}
fn clip(data: &[f32], channels: u16) -> Arc<AudioClip> {
    Arc::new(AudioClip::buffered(
        data.to_vec().into(),
        48_000,
        channels,
        (data.len() / usize::from(channels)) as u64,
        data.len() as f64 / f64::from(channels) / 48_000.0,
    ))
}
fn options(tail_frames: u32) -> SourceGraphOptions {
    SourceGraphOptions {
        tail_seconds: tail_frames as f32 / 48_000.0,
        control_capacity: 8,
    }
}
fn playback() -> SourceGraphDefinition {
    let mut graph = SourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "tone".into(),
                channels: 1,
                looping: true,
                autoplay: false,
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Input {
                name: "play".into(),
                signal: GraphSignal::Trigger,
                default: None,
            },
        )
        .node(
            3,
            SourceGraphNodeKind::Input {
                name: "gain".into(),
                signal: GraphSignal::Float,
                default: Some(GraphValue::Float(1.0)),
            },
        )
        .node(
            4,
            SourceGraphNodeKind::Gain {
                channels: 1,
                gain: 1.0,
            },
        )
        .node(
            5,
            SourceGraphNodeKind::Input {
                name: "done".into(),
                signal: GraphSignal::Trigger,
                default: None,
            },
        )
        .connect(pin(2, "out"), pin(1, "play"))
        .connect(pin(1, "audio"), pin(4, "audio"))
        .connect(pin(3, "out"), pin(4, "gain"))
        .output("audio", pin(4, "audio"))
        .output("finished", pin(5, "out"));
    graph
}
fn engine() -> (
    AudioState,
    MixerEngine,
    crossbeam_channel::Receiver<AudioCommand>,
) {
    engine_channels(1)
}

fn engine_channels(
    channels: u16,
) -> (
    AudioState,
    MixerEngine,
    crossbeam_channel::Receiver<AudioCommand>,
) {
    let config = AudioConfig {
        mix_layout: Some(acacia_audio_core::SpeakerLayout::for_channels(channels).unwrap()),
        buffer_size: 64,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(64);
    (
        AudioState::new(tx, &config),
        MixerEngine::new_from_config(&config),
        rx,
    )
}
fn apply(mixer: &mut MixerEngine, rx: &crossbeam_channel::Receiver<AudioCommand>) {
    while let Ok(command) = rx.try_recv() {
        mixer.apply_command(command).unwrap();
    }
}
fn render(mixer: &mut MixerEngine, output: &mut [f32]) {
    mixer.render(output, output.len(), 1, 48_000);
    mixer.advance_clock(output.len() as u64);
}

#[test]
fn graph_controls_land_on_exact_samples_with_bounded_credits_and_no_callback_allocation() {
    let graph = playback()
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            options(0),
            |_| Some(clip(&[0.25; 16], 1)),
        )
        .unwrap();
    let (mut audio, mut mixer, rx) = engine();
    let voice = audio
        .play(
            &graph,
            &PlayOptions {
                start_at: Some((3).into()),
                ..Default::default()
            },
        )
        .unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    // Deliberately submit out of timestamp order. Equal-time writes keep their order.
    audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.0), 9)
        .unwrap();
    audio.trigger_graph(voice, "play", 5).unwrap();
    audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.5), 7)
        .unwrap();
    audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.25), 7)
        .unwrap();
    audio.trigger_graph(voice, "done", 12).unwrap();
    assert!(
        audio
            .set_graph_value(voice, "gain", GraphValue::Boolean(true), 0)
            .is_err()
    );
    assert!(audio.trigger_graph(voice, "gain", 0).is_err());
    assert!(
        audio
            .set_graph_value(voice, "gain", GraphValue::Float(f32::NAN), 0)
            .is_err()
    );
    let mut output = [0.0; 16];
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        render(&mut mixer, &mut output);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(&output[..5], &[0.0; 5]);
    assert!(
        output[5..7].iter().all(|v| (*v - 0.25).abs() < 1e-6),
        "{output:?}"
    );
    assert!(output[7..9].iter().all(|v| (*v - 0.0625).abs() < 1e-6));
    assert_eq!(&output[9..], &[0.0; 7]);
    assert!(monitor.read().state.is_terminal());
    assert!(audio.trigger_graph(voice, "play", 20).is_err());
}

#[test]
fn graph_pause_keeps_future_controls_reserved_and_resume_applies_overdue_controls() {
    let graph = playback()
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            SourceGraphOptions {
                control_capacity: 2,
                ..options(0)
            },
            |_| Some(clip(&[0.25; 16], 1)),
        )
        .unwrap();
    let (mut audio, mut mixer, rx) = engine();
    let voice = audio.play(&graph, &PlayOptions::default()).unwrap();
    audio.trigger_graph(voice, "play", 10).unwrap();
    audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.5), 20)
        .unwrap();
    apply(&mut mixer, &rx);
    render(&mut mixer, &mut [0.0; 4]);
    assert!(matches!(
        audio.trigger_graph(voice, "play", 30),
        Err(AudioError::CommandQueueFull)
    ));
    audio.pause(voice).unwrap();
    apply(&mut mixer, &rx);
    let mut output = [9.0; 32];
    render(&mut mixer, &mut output);
    assert_eq!(output, [0.0; 32]);
    assert!(matches!(
        audio.trigger_graph(voice, "play", 40),
        Err(AudioError::CommandQueueFull)
    ));
    audio.resume(voice).unwrap();
    apply(&mut mixer, &rx);
    render(&mut mixer, &mut output);
    assert!(output.iter().all(|v| (*v - 0.125).abs() < 1e-6));
    audio.trigger_graph(voice, "done", 80).unwrap();
}

#[test]
fn graph_callback_partition_and_independent_instances_preserve_audio_rate_modulation() {
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Oscillator {
                options: OscillatorOptions {
                    frequency: 400.0,
                    ..Default::default()
                },
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Oscillator {
                options: OscillatorOptions {
                    frequency: 1200.0,
                    ..Default::default()
                },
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
        .connect(pin(2, "value"), pin(3, "gain"))
        .output("audio", pin(3, "audio"));
    let program = definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            options(0),
            |_| None,
        )
        .unwrap();
    let render_chunks = |chunks: &[usize]| {
        let (mut audio, mut mixer, rx) = engine();
        let voice = audio.play(&program, &PlayOptions::default()).unwrap();
        apply(&mut mixer, &rx);
        let mut output = Vec::new();
        for &n in chunks {
            let mut block = vec![0.0; n];
            render(&mut mixer, &mut block);
            output.extend(block);
        }
        audio.stop(voice, Fade::NONE).unwrap();
        apply(&mut mixer, &rx);
        output
    };
    let a = render_chunks(&[64, 64, 64]);
    let b = render_chunks(&[1, 7, 23, 33, 64, 11, 53]);
    assert_eq!(a, b);
    let mut oscillator =
        acacia_audio_voice::voice::oscillator::Oscillator::new(OscillatorOptions {
            frequency: 400.0,
            ..Default::default()
        });
    let mut modulator = acacia_audio_voice::voice::oscillator::Oscillator::new(OscillatorOptions {
        frequency: 1200.0,
        ..Default::default()
    });
    for sample in a {
        assert!(
            (sample - oscillator.sample(48_000, 1.0) * modulator.sample(48_000, 1.0)).abs() < 1e-6
        );
    }
}

#[test]
fn graph_delayed_feedback_renders_configured_tail_then_reclaims_without_allocating() {
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "impulse".into(),
                channels: 1,
                looping: false,
                autoplay: true,
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Delay {
                signal: GraphSignal::Audio { channels: 1 },
                frames: 2,
            },
        )
        .node(
            3,
            SourceGraphNodeKind::Gain {
                channels: 1,
                gain: 0.5,
            },
        )
        .node(
            4,
            SourceGraphNodeKind::Mix {
                channels: 1,
                inputs: 2,
            },
        )
        .connect(pin(1, "audio"), pin(4, "in_0"))
        .connect(pin(2, "out"), pin(3, "audio"))
        .connect(pin(3, "audio"), pin(4, "in_1"))
        .connect(pin(4, "audio"), pin(2, "in"))
        .output("audio", pin(4, "audio"))
        .output("finished", pin(1, "finished"));
    let program = definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            options(6),
            |_| Some(clip(&[0.5], 1)),
        )
        .unwrap();
    let (mut audio, mut mixer, rx) = engine();
    let voice = audio.play(&program, &PlayOptions::default()).unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    let mut output = [0.0; 12];
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        render(&mut mixer, &mut output);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(
        output,
        [
            0.5, 0.0, 0.25, 0.0, 0.125, 0.0, 0.0625, 0.0, 0.0, 0.0, 0.0, 0.0
        ]
    );
    assert!(monitor.read().state.is_terminal());
}

#[test]
fn graph_preparation_and_play_reject_invalid_sources_without_changing_voice_pool() {
    let definition = playback();
    assert!(
        definition
            .prepare(
                &acacia_audio_core::AudioMemory::default(),
                None,
                0,
                options(0),
                |_| { Some(clip(&[0.1], 1)) }
            )
            .is_err()
    );
    assert!(
        definition
            .prepare(
                &acacia_audio_core::AudioMemory::default(),
                None,
                48_000,
                options(0),
                |_| None
            )
            .is_err()
    );
    for settings in [
        SourceGraphOptions {
            tail_seconds: f32::NAN,
            ..options(0)
        },
        SourceGraphOptions {
            control_capacity: 0,
            ..options(0)
        },
    ] {
        assert!(
            definition
                .prepare(
                    &acacia_audio_core::AudioMemory::default(),
                    None,
                    48_000,
                    settings,
                    |_| Some(clip(&[0.1], 1))
                )
                .is_err()
        );
    }
    let program = definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            44_100,
            options(0),
            |_| Some(clip(&[0.1], 1)),
        )
        .unwrap();
    let (mut audio, _, rx) = engine();
    assert!(audio.play(&program, &PlayOptions::default()).is_err());
    let program = definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            options(0),
            |_| Some(clip(&[0.1], 1)),
        )
        .unwrap();
    assert!(
        audio
            .play(
                &program,
                &PlayOptions {
                    looping: true,
                    ..Default::default()
                }
            )
            .is_err()
    );
    assert!(rx.is_empty());
}

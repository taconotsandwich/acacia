use acacia_audio_core::{
    AudioError, BusId, channels::ChannelMixMatrix, clip::AudioClip, clip::AudioClipData,
};

use acacia_audio_clock::Fade;
use acacia_audio_device::{
    AudioState, source_graph::SourceGraphDefinition, source_graph::SourceGraphNodeKind,
};
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioConfig, source_graph::GraphPin,
    source_graph::SourceGraphOptions, state::options::PlayOptions,
};
use acacia_audio_pcm::push::AudioPcmStreamOptions;
use acacia_audio_voice::{
    voice::granular::GranularOptions, voice::oscillator::OscillatorOptions,
    voice::source::VoiceState, voice::time_stretch::TimeStretchOptions,
};
use crossbeam_channel::Receiver;

#[path = "channel_defaults.rs"]
mod defaults;

#[path = "channel_wide_sources.rs"]
mod wide_sources;

#[path = "ambisonic_playback.rs"]
mod ambisonic_playback;

fn engine(capacity: usize) -> (AudioState, MixerEngine, Receiver<AudioCommand>) {
    let config = AudioConfig {
        buffer_size: 32,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(capacity);
    (
        AudioState::new(tx, &config),
        MixerEngine::new_from_config(&config),
        rx,
    )
}

fn clip(channels: u16, rate: u32) -> AudioClip {
    let samples = (0..8192)
        .flat_map(|frame| {
            (0..channels)
                .map(move |channel| (frame as f32 * 0.03 + f32::from(channel)).sin() * 0.25)
        })
        .collect::<Vec<_>>();
    AudioClip::buffered(
        samples.into(),
        rate,
        channels,
        8192,
        8192.0 / f64::from(rate),
    )
}

fn apply(mixer: &mut MixerEngine, rx: &Receiver<AudioCommand>) {
    for command in rx.try_iter() {
        mixer.apply_command(command).unwrap();
    }
}

fn render(mixer: &mut MixerEngine, rx: &Receiver<AudioCommand>, output: &mut [f32]) {
    let frames = output.len() / 2;
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(mixer, rx);
        mixer.render(output, frames, 2, 48_000);
        mixer.advance_clock(frames as u64);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
}

fn stereo(gains: [f32; 4]) -> ChannelMixMatrix {
    ChannelMixMatrix::new(2, 2, gains.to_vec()).unwrap()
}

#[test]
fn eight_channel_sources_use_every_column_of_a_stereo_matrix() {
    let (mut audio, mut mixer, rx) = engine(8);
    let frame = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
    let source = AudioClip::buffered(frame.repeat(128).into(), 48_000, 8, 128, 0.0);
    let matrix = ChannelMixMatrix::new(
        8,
        2,
        vec![
            1.0, 0.0, 0.5, 0.0, -0.5, 0.0, 0.25, 0.0, 0.0, 1.0, 0.5, 0.25, 0.0, -0.5, 0.0, 0.25,
        ],
    )
    .unwrap();
    audio
        .play(
            &source,
            &PlayOptions {
                mix_matrix: Some(matrix),
                ..Default::default()
            },
        )
        .unwrap();
    let mut output = [0.0; 194];
    render(&mut mixer, &rx, &mut output);
    for frame in output.as_chunks::<2>().0 {
        assert!((frame[0] - 0.175).abs() < 1e-6);
        assert!((frame[1] - 0.35).abs() < 1e-6);
    }
}

#[test]
fn matrix_validation_and_backpressure_preserve_the_last_accepted_routing() {
    let (mut audio, _, rx) = engine(1);
    let source = clip(2, 48_000);
    for invalid in [
        ChannelMixMatrix::new(1, 2, vec![1.0; 2]).unwrap(),
        ChannelMixMatrix::new(2, 1, vec![1.0; 2]).unwrap(),
    ] {
        assert!(
            audio
                .play(
                    &source,
                    &PlayOptions {
                        mix_matrix: Some(invalid),
                        ..Default::default()
                    }
                )
                .is_err()
        );
        assert!(rx.is_empty());
    }
    let original = stereo([1.0, 0.0, 0.0, 1.0]);
    let voice = audio
        .play(
            &source,
            &PlayOptions {
                mix_matrix: Some(original.clone()),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(matches!(
        audio.set_voice_mix_matrix(voice, None),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(audio.voice_mix_matrix(voice).unwrap(), Some(&original));
    rx.recv().unwrap();
    let invalid = ChannelMixMatrix::new(1, 2, vec![1.0; 2]).unwrap();
    assert!(audio.set_voice_mix_matrix(voice, Some(&invalid)).is_err());
    assert!(rx.is_empty());
    let mut next = stereo([0.0, 1.0, -1.0, 0.0]);
    audio.set_voice_mix_matrix(voice, Some(&next)).unwrap();
    next.set_gain(0, 1, 9.0).unwrap();
    assert_eq!(
        audio.voice_mix_matrix(voice).unwrap().unwrap().gain(0, 1),
        Some(1.0)
    );
    let AudioCommand::SetVoiceMixMatrix {
        matrix: Some(matrix),
        ..
    } = rx.recv().unwrap()
    else {
        panic!("matrix update");
    };
    assert_eq!(matrix.gain(0, 1), Some(1.0));
    audio.set_voice_mix_matrix(voice, None).unwrap();
    assert!(audio.voice_mix_matrix(voice).unwrap().is_none());
    rx.recv().unwrap();
    audio.stop(voice, Fade::NONE).unwrap();
    assert!(audio.voice_mix_matrix(voice).is_err());
    assert!(audio.set_voice_mix_matrix(voice, Some(&next)).is_err());
}

#[test]
fn live_routing_survives_scheduling_pause_pan_and_clear_without_seeking() {
    let (mut audio, mut mixer, rx) = engine(16);
    let source = AudioClip::buffered([0.2, 0.4].repeat(200).into(), 48_000, 2, 200, 0.0);
    let voice = audio
        .play(
            &source,
            &PlayOptions {
                start_at: Some(3.into()),
                mix_matrix: Some(stereo([1.0, 0.0, 0.0, 1.0])),
                ..Default::default()
            },
        )
        .unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    audio
        .set_voice_mix_matrix(voice, Some(&stereo([0.0, 1.0, -1.0, 0.0])))
        .unwrap();
    let mut output = [0.0; 16];
    render(&mut mixer, &rx, &mut output);
    assert_eq!(&output[..6], &[0.0; 6]);
    assert_eq!(&output[6..], &[0.4, -0.2].repeat(5));
    assert_eq!(monitor.position_seconds(), 5.0 / 48_000.0);
    audio.pause(voice).unwrap();
    audio
        .set_voice_mix_matrix(voice, Some(&stereo([2.0, 0.0, 0.0, 1.0])))
        .unwrap();
    render(&mut mixer, &rx, &mut output);
    assert_eq!(output, [0.0; 16]);
    assert_eq!(monitor.position_seconds(), 5.0 / 48_000.0);
    audio.set_pan(voice, 0.5).unwrap();
    audio.resume(voice).unwrap();
    render(&mut mixer, &rx, &mut output);
    assert_eq!(output.as_slice(), &[0.2, 0.4].repeat(8));
    audio.set_pan(voice, 0.0).unwrap();
    audio.set_voice_mix_matrix(voice, None).unwrap();
    render(&mut mixer, &rx, &mut output);
    for frame in output.as_chunks::<2>().0 {
        assert!((frame[0] - 0.2 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        assert!((frame[1] - 0.4 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    }
    assert_eq!(monitor.position_seconds(), 21.0 / 48_000.0);
    assert!(mixer.drain_reclaims() >= 3);
}

#[test]
fn buffered_and_pcm_sources_apply_matrices_after_resampling_and_time_stretch() {
    for stream in [false, true] {
        for rate in [48_000, 32_000] {
            for stretched in [false, true] {
                let run = |matrix: ChannelMixMatrix| {
                    let (mut audio, mut mixer, rx) = engine(16);
                    let source = clip(2, rate);
                    let mut writer = None;
                    let options = TimeStretchOptions {
                        tempo: if stretched { 1.25 } else { 1.0 },
                        ..Default::default()
                    };
                    let voice = if stream {
                        let mut pcm = audio
                            .play_pcm_stream(AudioPcmStreamOptions {
                                sample_rate: rate,
                                channels: 2,
                                latency_ms: 500,
                                ..Default::default()
                            })
                            .unwrap();
                        let AudioClipData::Buffer(samples) = &source.data else {
                            unreachable!()
                        };
                        assert_eq!(pcm.write_interleaved(samples), 8192);
                        pcm.finish();
                        let voice = pcm.voice();
                        writer = Some(pcm);
                        audio.set_voice_mix_matrix(voice, Some(&matrix)).unwrap();
                        if stretched {
                            audio.set_time_stretch(voice, options).unwrap();
                        }
                        voice
                    } else {
                        audio
                            .play(
                                &source,
                                &PlayOptions {
                                    mix_matrix: Some(matrix),
                                    time_stretch: options,
                                    ..Default::default()
                                },
                            )
                            .unwrap()
                    };
                    let monitor = audio.voice_monitor(voice).unwrap();
                    let mut result = Vec::new();
                    for _ in 0..10 {
                        let mut block = [0.0; 194];
                        render(&mut mixer, &rx, &mut block);
                        result.extend(block);
                    }
                    drop(writer);
                    (result, monitor.position_seconds())
                };
                let (reference, position) = run(stereo([1.0, 0.0, 0.0, 1.0]));
                let (mixed, mixed_position) = run(stereo([0.0, -0.5, 2.0, 0.0]));
                assert_eq!(position, mixed_position);
                assert!(reference.iter().any(|value| value.abs() > 0.01));
                for (reference, mixed) in reference
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .zip(mixed.as_chunks::<2>().0)
                {
                    assert!((mixed[0] + reference[1] * 0.5).abs() < 1e-6);
                    assert!((mixed[1] - reference[0] * 2.0).abs() < 1e-6);
                }
            }
        }
    }
}

#[test]
fn mismatched_raw_matrix_commands_are_rejected_without_callback_deallocation() {
    let (mut audio, mut mixer, rx) = engine(8);
    let voice = audio
        .play(&clip(2, 48_000), &PlayOptions::default())
        .unwrap();
    apply(&mut mixer, &rx);
    let command = AudioCommand::SetVoiceMixMatrix {
        voice_id: voice,
        matrix: Some(
            acacia_audio_core::PreparedMixMatrix::new(
                ChannelMixMatrix::new(1, 2, vec![1.0; 2]).unwrap(),
                &audio.memory(),
            )
            .unwrap(),
        ),
    };
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        mixer.apply_command(command).unwrap();
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert!(
        mixer
            .active_voices
            .get(&voice)
            .unwrap()
            .mix_matrix
            .is_none()
    );
    assert!(mixer.drain_reclaims() > 0);
}

#[test]
fn oscillator_graph_and_granular_voices_route_their_generated_channels() {
    for source_kind in 0..3 {
        let run = |custom: bool| {
            let (mut audio, mut mixer, rx) = engine(8);
            let channels = if source_kind == 2 { 2 } else { 1 };
            let gains = if channels == 2 {
                vec![0.0, -0.5, 2.0, 0.0]
            } else {
                vec![-0.5, 2.0]
            };
            let identity = if channels == 2 {
                vec![1.0, 0.0, 0.0, 1.0]
            } else {
                vec![1.0, 1.0]
            };
            let options = PlayOptions {
                mix_matrix: Some(
                    ChannelMixMatrix::new(channels, 2, if custom { gains } else { identity })
                        .unwrap(),
                ),
                ..Default::default()
            };
            match source_kind {
                0 => {
                    audio
                        .play_oscillator(OscillatorOptions::default(), &options)
                        .unwrap();
                }
                1 => {
                    let mut graph = SourceGraphDefinition::default();
                    graph
                        .node(
                            1,
                            SourceGraphNodeKind::Oscillator {
                                options: OscillatorOptions::default(),
                            },
                        )
                        .output("audio", GraphPin::new(1, "audio"));
                    let graph = graph
                        .prepare(
                            &acacia_audio_core::AudioMemory::default(),
                            None,
                            48_000,
                            SourceGraphOptions::default(),
                            |_| None,
                        )
                        .unwrap();
                    audio.play(&graph, &options).unwrap();
                }
                _ => {
                    audio
                        .play_granular(
                            &clip(2, 48_000),
                            GranularOptions {
                                grain_seconds: 0.002,
                                grains_per_second: 1000.0,
                                ..Default::default()
                            },
                            &options,
                        )
                        .unwrap();
                }
            }
            let mut output = [0.0; 400];
            render(&mut mixer, &rx, &mut output);
            output
        };
        let reference = run(false);
        let mixed = run(true);
        assert!(reference.iter().any(|value| value.abs() > 0.01));
        for (reference, mixed) in reference
            .as_chunks::<2>()
            .0
            .iter()
            .zip(mixed.as_chunks::<2>().0)
        {
            assert!((mixed[0] + reference[1] * 0.5).abs() < 1e-6);
            assert!((mixed[1] - reference[0] * 2.0).abs() < 1e-6);
        }
    }
}

#[test]
fn voice_matrix_budget_refusal_preserves_control_render_and_queue_state() {
    let (mut audio, mut mixer, rx) = engine(8);
    let original = stereo([1.0, 0.0, 0.0, 1.0]);
    let voice = audio
        .play(
            &clip(2, 48_000),
            &PlayOptions {
                mix_matrix: Some(original.clone()),
                ..Default::default()
            },
        )
        .unwrap();
    apply(&mut mixer, &rx);
    let memory = audio.memory();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let replacement = stereo([0.0, -0.5, 2.0, 0.0]);
    assert!(matches!(
        audio.set_voice_mix_matrix(voice, Some(&replacement)),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(rx.is_empty());
    assert_eq!(audio.voice_mix_matrix(voice).unwrap(), Some(&original));
    assert_eq!(
        mixer
            .active_voices
            .get(&voice)
            .unwrap()
            .mix_matrix
            .as_deref(),
        Some(&original)
    );
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(None, u64::MAX).unwrap();
    audio
        .set_voice_mix_matrix(voice, Some(&replacement))
        .unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx)
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(audio.voice_mix_matrix(voice).unwrap(), Some(&replacement));
    assert_eq!(
        mixer
            .active_voices
            .get(&voice)
            .unwrap()
            .mix_matrix
            .as_deref(),
        Some(&replacement)
    );
    mixer.drain_reclaims();
}

#[test]
fn stream_default_matrix_refusal_does_not_consume_or_evict_a_voice_slot() {
    let config = AudioConfig {
        physical_voices: 1,
        virtual_voices: 1,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = MixerEngine::new_from_config(&config);
    let voice = audio.play(&clip(2, 48_000), &Default::default()).unwrap();
    apply(&mut mixer, &rx);
    let memory = audio.memory();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let (_producer, consumer) =
        acacia_audio_voice::voice::stream::streaming_voice(48_000, 2).unwrap();
    assert!(matches!(
        audio.play_stream(
            consumer,
            acacia_audio_device::state::stream::StreamPlay {
                ambisonic: None,
                retiring: None,
                concurrency: Default::default(),
                bus: BusId(0),
                volume: 1.0,
                priority: u8::MAX,
                fade_in: Fade::NONE,
            }
        ),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(rx.is_empty());
    assert_eq!(audio.voice_state(voice), VoiceState::Playing);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert!(mixer.active_voices.contains_key(&voice));
    memory.set_limit(None, u64::MAX).unwrap();
    let stream = audio
        .play_pcm_stream(AudioPcmStreamOptions {
            priority: u8::MAX,
            ..Default::default()
        })
        .unwrap();
    apply(&mut mixer, &rx);
    assert!(mixer.active_voices.contains_key(&stream.voice()));
}

use acacia_audio_core::VoiceId;
use acacia_audio_core::channels::ChannelMixMatrix;
use acacia_audio_core::channels::Speaker;
use acacia_audio_core::channels::SpeakerLayout;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::AudioState;
use acacia_audio_device::source_graph::SourceGraphDefinition;
use acacia_audio_device::source_graph::SourceGraphNodeKind;
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::source_graph::GraphPin;
use acacia_audio_mixer::source_graph::SourceGraphOptions;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_pcm::push::AudioPcmStreamOptions;
use acacia_audio_voice::voice::oscillator::OscillatorOptions;
use acacia_audio_voice::voice::source::VoiceSource;
use acacia_audio_voice::voice::time_stretch::TimeStretchOptions;

use super::*;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;

#[test]
fn graph_clip_nodes_normalize_speaker_order_before_graph_processing() {
    let source = AudioClip::buffered([0.2, 0.4].repeat(128).into(), 48_000, 2, 128, 0.0)
        .with_speaker_layout(
            SpeakerLayout::new(vec![Speaker::FrontRight, Speaker::FrontLeft]).unwrap(),
        )
        .unwrap();
    let run = |inside_graph: bool| {
        let (mut audio, mut mixer, rx) = engine(8);
        if inside_graph {
            let mut definition = SourceGraphDefinition::default();
            definition
                .node(
                    1,
                    SourceGraphNodeKind::Clip {
                        clip: "reordered".into(),
                        channels: 2,
                        looping: false,
                        autoplay: true,
                    },
                )
                .output("audio", GraphPin::new(1, "audio"));
            let graph = definition
                .prepare(
                    &acacia_audio_core::AudioMemory::default(),
                    None,
                    48_000,
                    SourceGraphOptions::default(),
                    |_| Some(std::sync::Arc::new(source.clone())),
                )
                .unwrap();
            audio.play(&graph, &PlayOptions::default()).unwrap();
        } else {
            audio.play(&source, &PlayOptions::default()).unwrap();
        }
        let mut output = [0.0; 128];
        render(&mut mixer, &rx, &mut output);
        output
    };
    let direct = run(false);
    assert_eq!(run(true), direct);
    assert!((direct[0] - 0.4 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    assert!((direct[1] - 0.2 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
}

#[test]
fn clearing_a_custom_matrix_restores_the_layout_captured_at_start() {
    let (mut audio, mut mixer, rx) = engine(8);
    let input = [0.1, 0.2, 0.05, 0.8, 0.03, 0.07];
    let mut source = AudioClip::buffered(input.repeat(256).into(), 48_000, 6, 256, 0.0)
        .with_speaker_layout(SpeakerLayout::surround_5_1())
        .unwrap();
    let voice = audio.play(&source, &PlayOptions::default()).unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let expected = [(0.1 + 0.08 * half) * half, (0.2 + 0.12 * half) * half];
    let mut output = [0.0; 16];
    render(&mut mixer, &rx, &mut output);
    for frame in output.as_chunks::<2>().0 {
        assert!((frame[0] - expected[0]).abs() < 1e-6);
        assert!((frame[1] - expected[1]).abs() < 1e-6);
    }
    assert!(audio.voice_mix_matrix(voice).unwrap().is_none());
    let mut gains = vec![0.0; 12];
    gains[3] = 0.25;
    let custom = ChannelMixMatrix::new(6, 2, gains).unwrap();
    audio.set_voice_mix_matrix(voice, Some(&custom)).unwrap();
    render(&mut mixer, &rx, &mut output);
    assert_eq!(output.as_slice(), [0.2, 0.0].repeat(8));
    std::sync::Arc::make_mut(&mut source.metadata).speaker_layout = None;
    audio.set_voice_mix_matrix(voice, None).unwrap();
    render(&mut mixer, &rx, &mut output);
    for frame in output.as_chunks::<2>().0 {
        assert!((frame[0] - expected[0]).abs() < 1e-6);
        assert!((frame[1] - expected[1]).abs() < 1e-6);
    }
    assert_eq!(monitor.position_seconds(), 24.0 / 48_000.0);
    assert!(mixer.drain_reclaims() > 0);
}

#[test]
fn reordered_clip_layouts_survive_resampling_and_time_stretch() {
    for rate in [48_000, 32_000] {
        for tempo in [1.0, 1.25] {
            let run = |reordered: bool| {
                let (mut audio, mut mixer, rx) = engine(8);
                let source = clip(2, rate)
                    .with_speaker_layout(if reordered {
                        SpeakerLayout::new(vec![Speaker::FrontRight, Speaker::FrontLeft]).unwrap()
                    } else {
                        SpeakerLayout::stereo()
                    })
                    .unwrap();
                audio
                    .play(
                        &source,
                        &PlayOptions {
                            time_stretch: TimeStretchOptions {
                                tempo,
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                    )
                    .unwrap();
                let mut result = Vec::new();
                for _ in 0..16 {
                    let mut output = [0.0; 194];
                    render(&mut mixer, &rx, &mut output);
                    result.extend(output);
                }
                result
            };
            let reference = run(false);
            let reordered = run(true);
            assert!(reference.iter().any(|sample| sample.abs() > 0.01));
            for (original, swapped) in reference
                .as_chunks::<2>()
                .0
                .iter()
                .zip(reordered.as_chunks::<2>().0)
            {
                assert!((original[0] - swapped[1]).abs() < 1e-6);
                assert!((original[1] - swapped[0]).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn mono_clip_pcm_and_generators_route_to_the_configured_center_speaker() {
    for kind in 0..4 {
        let config = AudioConfig {
            buffer_size: 32,
            mix_layout: Some(SpeakerLayout::surround_5_1()),
            ..Default::default()
        };
        let (tx, rx) = crossbeam_channel::bounded(8);
        let mut audio = AudioState::new(tx, &config);
        let mut mixer = MixerEngine::new_from_config(&config);
        let mut writer = None;
        match kind {
            0 => {
                audio
                    .play(&clip(1, 48_000), &PlayOptions::default())
                    .unwrap();
            }
            1 => {
                let mut pcm = audio
                    .play_pcm_stream(AudioPcmStreamOptions {
                        channels: 1,
                        sample_rate: 48_000,
                        latency_ms: 100,
                        ..Default::default()
                    })
                    .unwrap();
                assert_eq!(pcm.write_interleaved(&[0.25; 1024]), 1024);
                pcm.finish();
                writer = Some(pcm);
            }
            2 => {
                audio
                    .play_oscillator(OscillatorOptions::default(), &PlayOptions::default())
                    .unwrap();
            }
            _ => {
                let mut definition = SourceGraphDefinition::default();
                definition
                    .node(
                        1,
                        SourceGraphNodeKind::Oscillator {
                            options: OscillatorOptions::default(),
                        },
                    )
                    .output("audio", GraphPin::new(1, "audio"));
                let graph = definition
                    .prepare(
                        &acacia_audio_core::AudioMemory::default(),
                        None,
                        48_000,
                        SourceGraphOptions::default(),
                        |_| None,
                    )
                    .unwrap();
                audio.play(&graph, &PlayOptions::default()).unwrap();
            }
        }
        let mut output = [0.0; 384];
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            apply(&mut mixer, &rx);
            mixer.render(&mut output, 64, 6, 48_000);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        assert!(
            output
                .as_chunks::<6>()
                .0
                .iter()
                .any(|frame| frame[2].abs() > 0.01),
            "source {kind}"
        );
        assert!(output.as_chunks::<6>().0.iter().all(|frame| {
            frame
                .iter()
                .enumerate()
                .all(|(channel, sample)| channel == 2 || *sample == 0.0)
        }));
        drop(writer);
    }
}

#[test]
fn invalid_default_layout_matrices_are_rejected_even_with_a_valid_override() {
    let (_, mut mixer, _) = engine(8);
    let command = AudioCommand::PlayVoice {
        voice_id: VoiceId(1),
        source: VoiceSource::Buffer,
        clip_data: vec![0.25; 64].into(),
        clip_sample_rate: 48_000,
        clip_channels: 2,
        start: VoiceStart {
            mix_matrix: Some(
                acacia_audio_core::PreparedMixMatrix::new(
                    stereo([1.0, 0.0, 0.0, 1.0]),
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap(),
            ),
            default_mix_matrix: Some(
                acacia_audio_core::PreparedMixMatrix::new(
                    ChannelMixMatrix::new(1, 2, vec![1.0; 2]).unwrap(),
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap(),
            ),
            ..Default::default()
        },
    };
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        mixer.apply_command(command).unwrap();
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert!(mixer.active_voices.is_empty());
    assert!(mixer.drain_reclaims() > 0);
    let (mut audio, _, rx) = engine(8);
    let mut source = clip(2, 48_000);
    std::sync::Arc::make_mut(&mut source.metadata).speaker_layout = Some(SpeakerLayout::mono());
    assert!(audio.play(&source, &PlayOptions::default()).is_err());
    assert!(rx.is_empty());
}

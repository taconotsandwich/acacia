use crate::AudioState;
use crate::source_graph::AudioSourceGraphDefinition;
use crate::source_graph::SourceGraphNodeKind;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::channels::AudioChannelMixMatrix;
use acacia_audio_core::channels::AudioSpeaker;
use acacia_audio_core::channels::AudioSpeakerLayout;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_pcm::push::AudioPcmStreamOptions;
use acacia_audio_source_graph::AudioGraphPin;
use acacia_audio_source_graph::AudioSourceGraphOptions;
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;
use acacia_audio_voice::voice::source::VoiceSource;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions;

use super::*;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;

#[test]
fn graph_clip_nodes_normalize_speaker_order_before_graph_processing() {
    let source: AudioClip = AudioClip::buffered([0.2, 0.4].repeat(128).into(), 48_000, 2, 128, 0.0)
        .with_speaker_layout(AudioSpeakerLayout::new(vec![AudioSpeaker::FrontRight, AudioSpeaker::FrontLeft]).unwrap())
        .unwrap()
        .into();
    let run = |inside_graph: bool| {
        let (mut audio, mut mixer, rx) = engine(8);
        if inside_graph {
            let mut definition = AudioSourceGraphDefinition::default();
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
                .output("audio", AudioGraphPin::new(1, "audio"));
            let graph = definition
                .prepare(
                    &acacia_audio_core::AudioMemory::default(),
                    None,
                    48_000,
                    AudioSourceGraphOptions::default(),
                    |_| Some(std::sync::Arc::new(source.clone())),
                )
                .unwrap();
            audio.play(&graph, &AudioPlayOptions::default()).unwrap();
        } else {
            audio.play(&source, &AudioPlayOptions::default()).unwrap();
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
    let mut source: AudioClip = AudioClip::buffered(input.repeat(256).into(), 48_000, 6, 256, 0.0)
        .with_speaker_layout(AudioSpeakerLayout::surround_5_1())
        .unwrap()
        .into();
    let voice = audio.play(&source, &AudioPlayOptions::default()).unwrap();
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
    let custom = AudioChannelMixMatrix::new(6, 2, gains).unwrap();
    audio.set_voice_mix_matrix(voice, Some(&custom)).unwrap();
    render(&mut mixer, &rx, &mut output);
    assert_eq!(output.as_slice(), [0.2, 0.0].repeat(8));
    std::sync::Arc::make_mut(acacia_audio_core::engine::clip_metadata_mut(&mut source)).speaker_layout = None;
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
                        AudioSpeakerLayout::new(vec![AudioSpeaker::FrontRight, AudioSpeaker::FrontLeft]).unwrap()
                    } else {
                        AudioSpeakerLayout::stereo()
                    })
                    .unwrap();
                audio
                    .play(
                        &source,
                        &AudioPlayOptions {
                            time_stretch: AudioTimeStretchOptions {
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
            for (original, swapped) in reference.as_chunks::<2>().0.iter().zip(reordered.as_chunks::<2>().0) {
                assert!((original[0] - swapped[1]).abs() < 1e-6);
                assert!((original[1] - swapped[0]).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn mono_clip_pcm_and_generators_route_to_the_configured_center_speaker() {
    for kind in 0..4 {
        let config = AudioMixerSettings {
            buffer_size: 32,
            mix_layout: Some(AudioSpeakerLayout::surround_5_1()),
            ..Default::default()
        };
        let (tx, rx) = crossbeam_channel::bounded(8);
        let mut audio = AudioState::new(tx, &config);
        let mut mixer = MixerEngine::new_from_config(&config);
        let mut writer = None;
        match kind {
            0 => {
                audio.play(&clip(1, 48_000), &AudioPlayOptions::default()).unwrap();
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
                    .play_oscillator(AudioOscillatorOptions::default(), &AudioPlayOptions::default())
                    .unwrap();
            }
            _ => {
                let mut definition = AudioSourceGraphDefinition::default();
                definition
                    .node(
                        1,
                        SourceGraphNodeKind::Oscillator {
                            options: AudioOscillatorOptions::default(),
                        },
                    )
                    .output("audio", AudioGraphPin::new(1, "audio"));
                let graph = definition
                    .prepare(
                        &acacia_audio_core::AudioMemory::default(),
                        None,
                        48_000,
                        AudioSourceGraphOptions::default(),
                        |_| None,
                    )
                    .unwrap();
                audio.play(&graph, &AudioPlayOptions::default()).unwrap();
            }
        }
        let mut output = [0.0; 384];
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            apply(&mut mixer, &rx);
            mixer.render(&mut output, 64, 6, 48_000);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        assert!(
            output.as_chunks::<6>().0.iter().any(|frame| frame[2].abs() > 0.01),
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
        voice_id: AudioVoiceId::from_raw(1),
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
                    AudioChannelMixMatrix::new(1, 2, vec![1.0; 2]).unwrap(),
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
    std::sync::Arc::make_mut(acacia_audio_core::engine::clip_metadata_mut(&mut source)).speaker_layout =
        Some(AudioSpeakerLayout::mono());
    assert!(audio.play(&source, &AudioPlayOptions::default()).is_err());
    assert!(rx.is_empty());
}

use crate::AudioState;
use crate::source_graph::AudioSourceGraphDefinition;
use crate::source_graph::SourceGraphNodeKind;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::channels::AudioAmbisonicFormat;
use acacia_audio_core::channels::AudioSpeakerLayout;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::clip::AudioClipData;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer::{channels::soundfield::PreparedAmbisonic, command::VoiceStart};
use acacia_audio_pcm::engine::pcm_stream_voice;
use acacia_audio_pcm::push::AudioPcmStreamOptions;
use acacia_audio_source_graph::AudioGraphPin;
use acacia_audio_source_graph::AudioSourceGraphOptions;
use acacia_audio_spatial::AudioAmbisonicOptions;
use acacia_audio_spatial::{spatial::listeners::AudioListener, spatial::listeners::AudioListenerSelection};
use acacia_audio_voice::voice::source::VoiceSource;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions;
use acacia_core::engine::ToGlam;
use acacia_core::{Quaternion, Vector3};

use super::*;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use glam::Quat;

fn options() -> AudioPlayOptions {
    AudioPlayOptions {
        ambisonic: Some(AudioAmbisonicOptions::default()),
        ..Default::default()
    }
}

fn close(output: &[f32], expected: [f32; 2]) {
    for frame in output.as_chunks::<2>().0 {
        for (sample, expected) in frame.iter().zip(expected) {
            assert!((sample - expected).abs() < 1e-6, "{frame:?} != {expected}");
        }
    }
}

#[test]
fn invalid_ambisonic_source_rotations_reject_the_entire_voice_update() {
    let (mut audio, mut mixer, rx) = engine(8);
    let clip = AudioClip::buffered([1.0, 0.0, 0.0, 1.0].repeat(128).into(), 48_000, 4, 128, 0.0);
    let voice = audio.play(&clip, &options()).unwrap();
    let mut output = [0.0; 16];
    render(&mut mixer, &rx, &mut output);
    close(&output, [0.5, 0.5]);
    for rotation in [Quat::from_array([0.0; 4]), Quat::from_array([f32::NAN; 4])] {
        audio
            .try_send(AudioCommand::UpdateVoice {
                source_rotation: Some(rotation),
                voice_id: voice,
                listeners: AudioListenerSelection {
                    mask: 0,
                    ..Default::default()
                },
                volume: 0.0,
                playback_rate: 1.0,
                pan: 0.0,
                spatial: None,
            })
            .unwrap();
        render(&mut mixer, &rx, &mut output);
        close(&output, [0.5, 0.5]);
    }
    audio
        .try_send(AudioCommand::UpdateVoice {
            source_rotation: Some(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) * 2.0),
            voice_id: voice,
            listeners: AudioListenerSelection::default(),
            volume: 1.0,
            playback_rate: 1.0,
            pan: 0.0,
            spatial: None,
        })
        .unwrap();
    render(&mut mixer, &rx, &mut output);
    close(&output, [1.0, 0.0]);
}

#[test]
fn ambisonic_rotation_updates_scheduled_paused_and_playing_voices() {
    let (mut audio, mut mixer, rx) = engine(16);
    let source = AudioClip::buffered([1.0, 0.0, 0.0, 1.0].repeat(256).into(), 48_000, 4, 256, 0.0);
    let voice = audio
        .play(
            &source,
            &AudioPlayOptions {
                start_at: Some(3.into()),
                ..options()
            },
        )
        .unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    let left = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    audio.set_ambisonic_rotation(voice, left).unwrap();
    let mut output = [0.0; 16];
    render(&mut mixer, &rx, &mut output);
    assert_eq!(&output[..6], &[0.0; 6]);
    close(&output[6..], [1.0, 0.0]);
    assert_eq!(monitor.position_seconds(), 5.0 / 48_000.0);
    audio.pause(voice).unwrap();
    audio.set_ambisonic_rotation(voice, Quat::IDENTITY).unwrap();
    render(&mut mixer, &rx, &mut output);
    close(&output, [0.0; 2]);
    assert_eq!(monitor.position_seconds(), 5.0 / 48_000.0);
    audio.resume(voice).unwrap();
    render(&mut mixer, &rx, &mut output);
    close(&output, [0.5; 2]);
    audio
        .set_listener(
            0,
            Some(AudioListener {
                forward: Vector3::UNIT_X,
                ..Default::default()
            }),
        )
        .unwrap();
    render(&mut mixer, &rx, &mut output);
    close(&output, [0.0, 1.0]);
    audio.set_ambisonic_rotation(voice, left).unwrap();
    render(&mut mixer, &rx, &mut output);
    close(&output, [0.5; 2]);
    audio
        .set_voice_listeners(
            voice,
            AudioListenerSelection {
                mask: 0,
                ..Default::default()
            },
        )
        .unwrap();
    render(&mut mixer, &rx, &mut output);
    close(&output, [0.0; 2]);
}

#[test]
fn ambisonic_rejections_do_not_change_the_accepted_rotation() {
    let (mut audio, mut mixer, rx) = engine(1);
    assert!(audio.play(&clip(2, 48_000), &options()).is_err());
    assert!(rx.is_empty());
    let source = clip(4, 48_000);
    let invalid = AudioPlayOptions {
        mix_matrix: Some(
            AudioAmbisonicFormat::Ambix
                .decoding_matrix(&AudioSpeakerLayout::stereo())
                .unwrap(),
        ),
        ..options()
    };
    assert!(audio.play(&source, &invalid).is_err());
    assert!(
        audio
            .play(
                &source,
                &AudioPlayOptions {
                    spatializer: Some(acacia_audio_spatial::AudioSpatializer::new("builtin")),
                    ..options()
                }
            )
            .is_err()
    );
    assert!(rx.is_empty());
    let voice = audio.play(&source, &options()).unwrap();
    let rotation = Quat::from_rotation_y(1.0);
    assert!(matches!(
        audio.set_ambisonic_rotation(voice, rotation),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(
        audio.voice_ambisonic_options(voice).unwrap().unwrap().rotation,
        Quaternion::IDENTITY
    );
    apply(&mut mixer, &rx);
    assert!(audio.set_voice_mix_matrix(voice, None).is_err());
    for invalid in [Quat::from_array([0.0; 4]), Quat::from_array([f32::NAN; 4])] {
        assert!(audio.set_ambisonic_rotation(voice, invalid).is_err());
    }
    assert!(rx.is_empty());
    audio.set_ambisonic_rotation(voice, rotation * 2.0).unwrap();
    assert!(
        audio
            .voice_ambisonic_options(voice)
            .unwrap()
            .unwrap()
            .rotation
            .to_glam()
            .abs_diff_eq(rotation, 1e-6)
    );
    let mut output = [0.0; 16];
    render(&mut mixer, &rx, &mut output);
    audio.stop(voice, AudioFade::IMMEDIATE).unwrap();
    assert!(audio.set_ambisonic_rotation(voice, rotation).is_err());
    assert!(audio.voice_ambisonic_options(voice).is_err());
}

#[test]
fn ambisonic_pcm_buffered_and_stretched_sources_match_explicit_decoding() {
    for format in [AudioAmbisonicFormat::Ambix, AudioAmbisonicFormat::Fuma] {
        for stream in [false, true] {
            for rate in [48_000, 32_000] {
                for tempo in [1.0, 1.25] {
                    let run = |soundfield: bool| {
                        let (mut audio, mut mixer, rx) = engine(16);
                        let source = clip(4, rate);
                        let mut writer = None;
                        let ambisonic = soundfield.then_some(AudioAmbisonicOptions {
                            format,
                            ..Default::default()
                        });
                        let matrix =
                            (!soundfield).then(|| format.decoding_matrix(&AudioSpeakerLayout::stereo()).unwrap());
                        let stretch = AudioTimeStretchOptions {
                            tempo,
                            ..Default::default()
                        };
                        let voice = if stream {
                            let mut pcm = audio
                                .play_pcm_stream(AudioPcmStreamOptions {
                                    channels: 4,
                                    sample_rate: rate,
                                    latency_ms: 500,
                                    ambisonic,
                                    ..Default::default()
                                })
                                .unwrap();
                            let AudioClipData::Buffer(samples) = acacia_audio_core::engine::clip_data(&source) else {
                                unreachable!()
                            };
                            assert_eq!(pcm.write_interleaved(samples), 8192);
                            pcm.finish();
                            let voice = pcm_stream_voice(&pcm);
                            if let Some(matrix) = &matrix {
                                audio.set_voice_mix_matrix(voice, Some(matrix)).unwrap();
                            }
                            audio.set_time_stretch(voice, stretch).unwrap();
                            writer = Some(pcm);
                            voice
                        } else {
                            audio
                                .play(
                                    &source,
                                    &AudioPlayOptions {
                                        ambisonic,
                                        mix_matrix: matrix,
                                        time_stretch: stretch,
                                        ..Default::default()
                                    },
                                )
                                .unwrap()
                        };
                        let monitor = audio.voice_monitor(voice).unwrap();
                        let mut result = Vec::new();
                        for _ in 0..10 {
                            let mut output = [0.0; 194];
                            render(&mut mixer, &rx, &mut output);
                            result.extend(output);
                        }
                        drop(writer);
                        (result, monitor.position_seconds())
                    };
                    let (expected, position) = run(false);
                    let (actual, actual_position) = run(true);
                    assert_eq!(position, actual_position);
                    assert!(expected.iter().any(|sample| sample.abs() > 0.01));
                    for (actual, expected) in actual.into_iter().zip(expected) {
                        assert!((actual - expected).abs() < 1e-6);
                    }
                }
            }
        }
    }
}

#[test]
fn ambisonic_effect_tails_obey_current_listener_volume_and_removal() {
    for volume in [None, Some(0.5)] {
        let config = AudioMixerSettings {
            sample_rate: 1_000,
            mix_layout: Some(AudioSpeakerLayout::stereo()),
            ..Default::default()
        };
        let (tx, rx) = crossbeam_channel::bounded(16);
        let mut audio = AudioState::new(tx, &config);
        let mut mixer = MixerEngine::new_from_config(&config);
        mixer.clock = audio.clock_handle();
        let source = AudioClip::buffered(vec![1.0, 1.0, 0.0, 0.0].into(), 1_000, 4, 1, 0.001);
        let voice = audio.play(&source, &options()).unwrap();
        let monitor = audio.voice_monitor(voice).unwrap();
        audio
            .add_effect(
                voice,
                &AudioEffectConfig::Delay {
                    time_ms: 4.0,
                    feedback: 0.0,
                    mix: 1.0,
                },
            )
            .unwrap();
        apply(&mut mixer, &rx);
        let mut output = [0.0; 4];
        mixer.render(&mut output, 2, 2, 1_000);
        mixer.advance_clock(2);
        assert_eq!(output, [0.0; 4]);
        assert_eq!(monitor.read().state, AudioRenderState::Playing);
        audio
            .set_listener(
                0,
                volume.map(|volume| AudioListener {
                    volume,
                    ..Default::default()
                }),
            )
            .unwrap();
        let mut output = [0.0; 8];
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            apply(&mut mixer, &rx);
            mixer.render(&mut output, 4, 2, 1_000);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        assert_eq!(output, [0.0, 0.0, 0.0, 0.0, volume.unwrap_or(0.0), 0.0, 0.0, 0.0]);
        assert_eq!(monitor.read().state, AudioRenderState::Finished);
        assert!(mixer.drain_reclaims() > 0);
    }
}

#[test]
fn raw_ambisonic_commands_validate_source_and_output_width_without_realtime_drops() {
    for (channels, layout) in [(3, AudioSpeakerLayout::stereo()), (4, AudioSpeakerLayout::mono())] {
        let (_, mut mixer, _) = engine(8);
        let command = AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: vec![0.25; usize::from(channels) * 128].into(),
            clip_sample_rate: 48_000,
            clip_channels: channels,
            start: VoiceStart {
                ambisonic: Some(
                    PreparedAmbisonic::new(Default::default(), &layout, &acacia_audio_core::AudioMemory::default())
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
    }
}

#[test]
fn ambisonic_graph_output_rotates_across_surround_speakers_without_feeding_lfe() {
    let config = AudioMixerSettings {
        mix_layout: Some(AudioSpeakerLayout::surround_5_1()),
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = MixerEngine::new_from_config(&config);
    let source = std::sync::Arc::new(AudioClip::buffered(
        [1.0, 0.0, 0.0, 1.0].repeat(32).into(),
        48_000,
        4,
        32,
        0.0,
    ));
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "field".into(),
                channels: 4,
                looping: true,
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
            |_| Some(source.clone()),
        )
        .unwrap();
    let voice = audio.play(&graph, &options()).unwrap();
    let mut output = [0.0; 48];
    for front in [true, false] {
        if !front {
            audio
                .set_ambisonic_rotation(voice, Quat::from_rotation_y(std::f32::consts::PI))
                .unwrap();
        }
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            apply(&mut mixer, &rx);
            mixer.render(&mut output, 8, 6, 48_000);
            mixer.advance_clock(8);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        for frame in output.as_chunks::<6>().0 {
            assert_eq!(frame[3], 0.0);
            assert!((frame[2] - if front { 0.4 } else { 0.0 }).abs() < 1e-6);
            assert!((frame[0] - frame[1]).abs() < 1e-6);
            assert!((frame[4] - frame[5]).abs() < 1e-6);
            assert_eq!(frame[0] > frame[4], front);
        }
    }
}

#[test]
fn clip_soundfield_metadata_selects_decoding_and_shares_original_pcm() {
    let original = AudioClip::buffered([1.0, 1.0, 0.0, 0.0].repeat(64).into(), 48_000, 4, 64, 0.0);
    let tagged = original
        .clone()
        .with_ambisonic_format(Some(AudioAmbisonicFormat::Ambix))
        .unwrap();
    let (AudioClipData::Buffer(left), AudioClipData::Buffer(right)) = (
        acacia_audio_core::engine::clip_data(&original),
        acacia_audio_core::engine::clip_data(&tagged),
    ) else {
        unreachable!()
    };
    assert!(std::sync::Arc::ptr_eq(left, right));
    assert_eq!(original.ambisonic_format(), None);
    assert!(tagged.clone().with_speaker_layout(AudioSpeakerLayout::quad()).is_err());
    let cleared = tagged.clone().with_ambisonic_format(None).unwrap();
    assert!(cleared.clone().with_speaker_layout(AudioSpeakerLayout::quad()).is_ok());
    assert!(
        clip(2, 48_000)
            .with_ambisonic_format(Some(AudioAmbisonicFormat::Ambix))
            .is_err()
    );
    let (mut audio, mut mixer, rx) = engine(8);
    let voice = audio.play(&tagged, &AudioPlayOptions::default()).unwrap();
    assert_eq!(
        audio.voice_ambisonic_options(voice).unwrap().unwrap().format,
        AudioAmbisonicFormat::Ambix
    );
    let mut output = [0.0; 16];
    render(&mut mixer, &rx, &mut output);
    close(&output, [1.0, 0.0]);
}

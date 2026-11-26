use crate::*;
use acacia_audio_clock::Fade;
use acacia_audio_core::{
    AudioError, channels::AmbisonicFormat, channels::SpeakerLayout, clip::AudioClip,
    clip::AudioClipData,
};

use acacia_audio_spatial::{
    spatial::ListenerState, spatial::listeners::AudioListener, spatial::listeners::ListenerBlend,
    spatial::listeners::ListenerSelection, spatial::occlusion::OcclusionParams,
};

#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::state::options::Placement;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig, state::options::PlayOptions};
use acacia_audio_pcm::push::AudioPcmStreamOptions;
use acacia_audio_spatial::AmbisonicOptions;
use acacia_audio_voice::{
    voice::stream::streaming_voice_with_latency, voice::time_stretch::TimeStretchOptions,
};
use crossbeam_channel::Receiver;
use glam::Vec3;

fn engine(capacity: usize) -> (AudioState, MixerEngine, Receiver<AudioCommand>) {
    let config = AudioConfig {
        buffer_size: 32,
        physical_voices: 2,
        virtual_voices: 4,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(capacity);
    let audio = AudioState::new(tx, &config);
    let mut mixer = MixerEngine::new_from_config(&config);
    mixer.clock = audio.clock_handle();
    (audio, mixer, rx)
}

fn clip(frame: &[f32]) -> AudioClip {
    AudioClip::buffered(
        frame.repeat(8192).into(),
        48_000,
        frame.len() as u16,
        8192,
        0.0,
    )
}

fn render(mixer: &mut MixerEngine, rx: &Receiver<AudioCommand>, output: &mut [f32]) {
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for command in rx.try_iter() {
            mixer.apply_command(command).unwrap();
        }
        mixer.render(output, output.len() / 2, 2, 48_000);
        mixer.advance_clock((output.len() / 2) as u64);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
}

fn blocked() -> OcclusionParams {
    OcclusionParams {
        occlusion: 1.0,
        obstruction: 0.0,
    }
}

fn listeners(audio: &AudioState, soundfield: bool) {
    for index in [0, 7] {
        let position = if index == 0 { -Vec3::X } else { Vec3::X };
        audio
            .set_listener(
                index,
                Some(AudioListener {
                    state: ListenerState {
                        position,
                        forward: if soundfield && index == 7 {
                            -Vec3::Z
                        } else {
                            Vec3::Z
                        },
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            )
            .unwrap();
    }
}

fn selection() -> ListenerSelection {
    ListenerSelection {
        mask: 0x81,
        blend: ListenerBlend::Weighted,
    }
}

fn close(frame: &[f32], expected: [f32; 2]) {
    for (actual, expected) in frame.iter().zip(expected) {
        assert!((actual - expected).abs() < 1e-5, "{frame:?} != {expected}");
    }
}

#[test]
fn listener_occlusion_controls_are_transactional_and_validate_scheduled_handles() {
    let (mut audio, mut mixer, rx) = engine(1);
    let voice = audio
        .play(
            &clip(&[1.0]),
            &PlayOptions {
                start_at: Some(128.into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(audio.voice_listener_occlusion(voice, 7).unwrap(), None);
    assert!(matches!(
        audio.set_listener_occlusion(voice, 7, Some(blocked())),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(audio.voice_listener_occlusion(voice, 7).unwrap(), None);
    for (listener, value) in [
        (8, None),
        (
            0,
            Some(OcclusionParams {
                occlusion: f32::NAN,
                obstruction: 0.0,
            }),
        ),
    ] {
        assert!(
            audio
                .set_listener_occlusion(voice, listener, value)
                .is_err()
        );
    }
    mixer.apply_command(rx.recv().unwrap()).unwrap();
    audio
        .set_listener_occlusion(voice, 7, Some(blocked()))
        .unwrap();
    assert_eq!(
        audio.voice_listener_occlusion(voice, 7).unwrap(),
        Some(blocked())
    );
    assert!(audio.set_listener_occlusion(voice, 7, None).is_err());
    assert_eq!(
        audio.voice_listener_occlusion(voice, 7).unwrap(),
        Some(blocked())
    );
    let mut output = [0.0; 512];
    render(&mut mixer, &rx, &mut output);
    assert_eq!(
        mixer.active_voices.get(&voice).unwrap().listener_occlusion[7],
        Some(blocked())
    );
    for (listener, occlusion) in [
        (usize::MAX, None),
        (
            0,
            Some(OcclusionParams {
                occlusion: 2.0,
                obstruction: 0.0,
            }),
        ),
    ] {
        audio
            .try_send(AudioCommand::SetVoiceListenerOcclusion {
                voice_id: voice,
                listener,
                occlusion,
            })
            .unwrap();
        render(&mut mixer, &rx, &mut output);
    }
    assert_eq!(
        mixer.active_voices.get(&voice).unwrap().listener_occlusion[0],
        None
    );
    audio.set_listener_occlusion(voice, 7, None).unwrap();
    render(&mut mixer, &rx, &mut output);
    assert_eq!(audio.voice_listener_occlusion(voice, 7).unwrap(), None);
    audio.stop(voice, Fade::NONE).unwrap();
    assert!(audio.voice_listener_occlusion(voice, 7).is_err());
    assert!(audio.set_listener_occlusion(voice, 7, None).is_err());
}

#[cfg(feature = "dimension-3d")]
#[test]
fn point_listener_occlusion_leaves_the_clear_path_and_manual_filter_independent() {
    let (mut audio, mut mixer, rx) = engine(16);
    listeners(&audio, false);
    let voice = audio
        .play(
            &clip(&[1.0]),
            &PlayOptions {
                placement: Some(Placement::At3D(Vec3::ZERO)),
                listeners: selection(),
                ..Default::default()
            },
        )
        .unwrap();
    audio
        .set_listener_occlusion(voice, 0, Some(blocked()))
        .unwrap();
    let mut output = [0.0; 4096];
    render(&mut mixer, &rx, &mut output);
    close(&output[4094..], [0.175, 0.5]);
    audio
        .set_occlusion(
            voice,
            OcclusionParams {
                occlusion: 0.0,
                obstruction: 1.0,
            },
        )
        .unwrap();
    render(&mut mixer, &rx, &mut output);
    close(&output[4094..], [0.105, 0.3]);
    audio.set_listener_occlusion(voice, 0, None).unwrap();
    render(&mut mixer, &rx, &mut output[..2]);
    close(&output[..2], [0.3, 0.3]);
}

#[test]
fn ambisonic_listener_occlusion_filters_before_combining_orientations() {
    for format in [AmbisonicFormat::Ambix, AmbisonicFormat::Fuma] {
        for stream in [false, true] {
            for tempo in [1.0, 1.25] {
                let (mut audio, mut mixer, rx) = engine(16);
                listeners(&audio, true);
                let frame = match format {
                    AmbisonicFormat::Ambix => [1.0, 1.0, 0.0, 0.0],
                    AmbisonicFormat::Fuma => [std::f32::consts::FRAC_1_SQRT_2, 0.0, 1.0, 0.0],
                };
                let source = clip(&frame);
                let options = PlayOptions {
                    ambisonic: Some(AmbisonicOptions {
                        format,
                        ..Default::default()
                    }),
                    time_stretch: TimeStretchOptions {
                        tempo,
                        ..Default::default()
                    },
                    listeners: selection(),
                    ..Default::default()
                };
                let mut writer = None;
                let voice = if stream {
                    let mut pcm = audio
                        .play_pcm_stream(AudioPcmStreamOptions {
                            channels: 4,
                            sample_rate: 48_000,
                            latency_ms: 500,
                            ambisonic: options.ambisonic,
                            ..Default::default()
                        })
                        .unwrap();
                    let AudioClipData::Buffer(samples) = &source.data else {
                        unreachable!()
                    };
                    assert_eq!(pcm.write_interleaved(samples), 8192);
                    pcm.finish();
                    let voice = pcm.voice();
                    audio.set_voice_listeners(voice, options.listeners).unwrap();
                    audio.set_time_stretch(voice, options.time_stretch).unwrap();
                    writer = Some(pcm);
                    voice
                } else {
                    audio.play(&source, &options).unwrap()
                };
                audio
                    .set_listener_occlusion(voice, 0, Some(blocked()))
                    .unwrap();
                let mut output = [0.0; 4096];
                render(&mut mixer, &rx, &mut output);
                close(&output[4094..], [0.175, 0.5]);
                audio.set_listener_occlusion(voice, 0, None).unwrap();
                render(&mut mixer, &rx, &mut output[..2]);
                close(&output[..2], [0.5, 0.5]);
                audio
                    .set_listener_occlusion(voice, 7, Some(blocked()))
                    .unwrap();
                render(&mut mixer, &rx, &mut output);
                close(&output[4094..], [0.5, 0.175]);
                drop(writer);
            }
        }
    }
}

#[test]
fn listener_occlusion_removed_slots_reset_their_filter_history() {
    let (mut audio, mut mixer, rx) = engine(16);
    listeners(&audio, true);
    let voice = audio
        .play(
            &clip(&[1.0, 1.0, 0.0, 0.0]),
            &PlayOptions {
                ambisonic: Some(AmbisonicOptions::default()),
                listeners: selection(),
                ..Default::default()
            },
        )
        .unwrap();
    audio
        .set_listener_occlusion(voice, 0, Some(blocked()))
        .unwrap();
    let mut output = [0.0; 4096];
    render(&mut mixer, &rx, &mut output);
    let previous = audio.listener(0).unwrap();
    audio.set_listener(0, None).unwrap();
    render(&mut mixer, &rx, &mut output[..2]);
    close(&output[..2], [0.0, 1.0]);
    audio.set_listener(0, previous).unwrap();
    render(&mut mixer, &rx, &mut output[..2]);
    assert!(output[0] > 0.0 && output[0] < 0.02);
    assert!((output[1] - 0.5).abs() < 1e-6);
}

#[test]
fn ambisonic_listener_paths_preserve_speaker_width_during_tape_playback() {
    for layout in [
        SpeakerLayout::mono(),
        SpeakerLayout::stereo(),
        SpeakerLayout::surround_7_1_4(),
    ] {
        for stream in [false, true] {
            let config = AudioConfig {
                buffer_size: 32,
                mix_layout: Some(layout.clone()),
                ..Default::default()
            };
            let channels = layout.channels();
            let (tx, rx) = crossbeam_channel::bounded(16);
            let mut audio = AudioState::new(tx, &config);
            let mut mixer = MixerEngine::new_from_config(&config);
            mixer.clock = audio.clock_handle();
            let frame = [1.0, 0.2, 0.3, 0.4];
            let source = clip(&frame);
            let voice = audio
                .play(
                    &source,
                    &PlayOptions {
                        ambisonic: Some(AmbisonicOptions::default()),
                        ..Default::default()
                    },
                )
                .unwrap();
            let mut command = rx.recv().unwrap();
            let writer = if stream {
                let AudioCommand::PlayVoice { start, .. } = command else {
                    unreachable!()
                };
                let (mut producer, stream) = streaming_voice_with_latency(48_000, 4, 500).unwrap();
                let AudioClipData::Buffer(samples) = &source.data else {
                    unreachable!()
                };
                assert_eq!(producer.write_interleaved(samples), 8192);
                producer.finish();
                command = AudioCommand::PlayStream {
                    voice_id: voice,
                    stream,
                    release: None,
                    start,
                };
                Some(producer)
            } else {
                None
            };
            mixer.apply_command(command).unwrap();
            audio.set_tape_speed(voice, 0.75, Fade::NONE).unwrap();
            audio
                .set_listener_occlusion(voice, 0, Some(blocked()))
                .unwrap();
            let mut expected = vec![0.0; channels];
            AmbisonicFormat::Ambix
                .decoding_matrix(&layout)
                .unwrap()
                .process(&frame, &mut expected)
                .unwrap();
            let mut output = vec![0.0; channels * 97];
            for _ in 0..16 {
                let operations =
                    acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                        for command in rx.try_iter() {
                            mixer.apply_command(command).unwrap();
                        }
                        mixer.render(&mut output, 97, channels, 48_000);
                        mixer.advance_clock(97);
                    });
                assert_eq!((operations.allocations, operations.deallocations), (0, 0));
            }
            for (actual, expected) in output[output.len() - channels..].iter().zip(expected) {
                assert!((actual - expected * 0.75 * 0.35).abs() < 1e-5);
            }
            drop(writer);
        }
    }
}

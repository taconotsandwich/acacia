use super::*;
use crate::AudioMixer;
use acacia_audio_clock::AudioEffect;
use acacia_audio_clock::AudioEffectTargetKind;
use acacia_audio_core::channels::AudioChannelMixMatrix;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::mixer::compensation::LatencyCompensationState;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

fn dynamics(key: Option<AudioBusId>) -> AudioEffectConfig {
    let mut config = AudioEffectConfig::for_kind(AudioEffectKind::MultibandDynamics).unwrap();
    if let AudioEffectConfig::MultibandDynamics {
        sidechain,
        lookahead_ms,
        bands,
        ..
    } = &mut config
    {
        *sidechain = key;
        *lookahead_ms = 1.0;
        for band in bands {
            band.upper_threshold_db = -24.0;
            band.upper_ratio = 10.0;
            band.attack_ms = 0.0;
            band.release_ms = 10.0;
        }
    }
    config
}

fn setup(reverse: bool, on_voice: bool, key_gain: f32) -> (Run, AudioMixer, AudioEffect) {
    setup_latencies(reverse, on_voice, key_gain, 0, 0)
}

fn delay(frames: usize) -> AudioEffectConfig {
    AudioEffectConfig::Limiter {
        ceiling_db: 0.0,
        lookahead_ms: frames as f32 / 48.0,
        release_ms: 0.0,
    }
}

fn setup_latencies(
    reverse: bool,
    on_voice: bool,
    key_gain: f32,
    key_frames: usize,
    prefix_frames: usize,
) -> (Run, AudioMixer, AudioEffect) {
    let mut config = AudioMixerSettings {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        buses: vec![
            AudioBusConfig {
                name: "Program".into(),
                id: Some(41),
                ..Default::default()
            },
            AudioBusConfig {
                name: "Key".into(),
                id: Some(9),
                effects: if key_frames == 0 {
                    vec![]
                } else {
                    vec![delay(key_frames)]
                },
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    if reverse {
        config.buses.reverse();
    }
    let mut run = Run::configured(config.clone());
    let mut mixer = AudioMixer::new(run.audio.mixer_parts(), &config).unwrap();
    let mut program = None;
    for (bus, gain) in [(AudioBusId::from_raw(41), 0.4), (AudioBusId::from_raw(9), key_gain)] {
        let samples: Vec<_> = (0..4096)
            .flat_map(|frame| {
                let value = (frame as f32 * 0.17).sin() * gain;
                [value, -value]
            })
            .collect();
        let clip = AudioClip::buffered(samples.into(), 48000, 2, 4096, 4096.0 / 48000.0);
        let voice = run
            .audio
            .play(
                &clip,
                &AudioPlayOptions {
                    bus,
                    looping: true,
                    mix_matrix: Some(AudioChannelMixMatrix::new(2, 2, vec![1.0, 0.0, 0.0, 1.0]).unwrap()),
                    ..Default::default()
                },
            )
            .unwrap();
        if bus == AudioBusId::from_raw(41) {
            program = Some(voice);
        }
    }
    if prefix_frames != 0 {
        if on_voice {
            run.audio.add_effect(program.unwrap(), &delay(prefix_frames)).unwrap();
        } else {
            mixer
                .add_effect(AudioBusId::from_raw(41), &delay(prefix_frames))
                .unwrap();
        }
    }
    let handle = if on_voice {
        run.audio
            .add_effect(program.unwrap(), &dynamics(Some(AudioBusId::from_raw(9))))
            .unwrap()
    } else {
        mixer
            .add_effect(AudioBusId::from_raw(41), &dynamics(Some(AudioBusId::from_raw(9))))
            .unwrap()
    };
    (run, mixer, handle)
}

fn program_output(run: &mut Run, chunks: &[usize]) -> Vec<f32> {
    let mut output = Vec::new();
    let mut frames = 0;
    for count in chunks.iter().copied().cycle() {
        let count = count.min(4096 - frames);
        run.render(count);
        let bus = run.mixer.graph.find_bus_mut(AudioBusId::from_raw(41)).unwrap();
        output.extend_from_slice(&bus.mix_buffer[..count * 2]);
        frames += count;
        if frames == 4096 {
            return output;
        }
    }
    unreachable!()
}

#[test]
fn external_sidechain_matches_bus_and_voice_processing_across_key_order_and_callback_sizes() {
    let (mut reference, _, _) = setup(false, false, 0.8);
    let expected = program_output(&mut reference, &[64]);
    assert!(expected.iter().any(|sample| sample.abs() > 0.01));
    for reverse in [false, true] {
        for on_voice in [false, true] {
            let (mut run, _, _) = setup(reverse, on_voice, 0.8);
            let actual = program_output(&mut run, &[1, 7, 37, 64, 13]);
            for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
                assert_eq!(actual, expected, "reverse={reverse}, voice={on_voice}, sample={index}");
            }
            let (mut silent, _, _) = setup(reverse, on_voice, 0.0);
            let silent = program_output(&mut silent, &[31, 64]);
            let energy = |samples: &[f32]| samples[4096..].iter().map(|x| x * x).sum::<f32>();
            assert!(energy(&expected) < energy(&silent) * 0.1);
        }
    }
}

#[test]
fn external_sidechain_checkpoint_replays_detector_history_and_live_route_changes() {
    for on_voice in [false, true] {
        let (mut run, mut mixer, handle) = setup(false, on_voice, 0.8);
        run.render(311);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(137);
        for key in [
            Some(AudioBusId::from_raw(41)),
            None,
            Some(AudioBusId::from_raw(9)),
            Some(AudioBusId::MASTER),
        ] {
            if on_voice {
                run.audio.set_effect_sidechain(handle, key).unwrap();
                assert_eq!(run.audio.effect(handle).unwrap().sidechain, key);
            } else {
                mixer.set_effect_sidechain(handle, key).unwrap();
                assert_eq!(mixer.effect(handle).unwrap().sidechain, key);
            }
            run.render(179);
        }
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.unavailable, 0);
        assert_eq!(log.status.missed_commands, 0);
        assert_eq!(replay(log.clone(), &[1, 37, 211]), run.samples);
        assert_eq!(replay(log, &[4096]), run.samples);
    }
}

#[test]
fn external_sidechain_controls_reject_invalid_keys_stale_handles_and_queue_pressure() {
    for on_voice in [false, true] {
        let (mut run, mut mixer, handle) = setup(false, on_voice, 0.8);
        run.render(1);
        let change = |run: &mut Run, mixer: &mut AudioMixer, handle, key| {
            if on_voice {
                run.audio.set_effect_sidechain(handle, key)
            } else {
                mixer.set_effect_sidechain(handle, key)
            }
        };
        assert!(change(&mut run, &mut mixer, handle, Some(AudioBusId::from_raw(999))).is_err());
        while run
            .audio
            .try_send(AudioCommand::SetMasterVolume { volume: 1.0 })
            .is_ok()
        {}
        assert!(matches!(
            change(&mut run, &mut mixer, handle, None),
            Err(AudioError::CommandQueueFull)
        ));
        let effect = if on_voice {
            run.audio.effect(handle)
        } else {
            mixer.effect(handle)
        }
        .unwrap();
        assert_eq!(effect.sidechain, Some(AudioBusId::from_raw(9)));
        assert_eq!(effect.latency_frames, 112);
        run.render(1);
        change(&mut run, &mut mixer, handle, None).unwrap();
        run.render(1);
        if let AudioEffectTargetKind::Voice(voice) = handle.target_kind() {
            assert_eq!(run.audio.effect_latency_frames(handle), Some(48));
            run.audio.remove_effect(handle).unwrap();
            let gain = run
                .audio
                .add_effect(voice, &AudioEffectConfig::Gain { gain_db: 0.0 })
                .unwrap();
            assert!(
                run.audio
                    .set_effect_sidechain(gain, Some(AudioBusId::from_raw(9)))
                    .is_err()
            );
        } else {
            assert_eq!(mixer.effect_latency_frames(handle), Some(48));
            mixer.remove_effect(handle).unwrap();
            let gain = mixer
                .add_effect(AudioBusId::from_raw(41), &AudioEffectConfig::Gain { gain_db: 0.0 })
                .unwrap();
            assert!(mixer.set_effect_sidechain(gain, Some(AudioBusId::from_raw(9))).is_err());
        }
        assert!(change(&mut run, &mut mixer, handle, None).is_err());
    }
}

#[test]
fn external_sidechain_compensation_aligns_the_key_with_the_delayed_program() {
    for on_voice in [false, true] {
        for (key_frames, prefix_frames) in [(0, 0), (83, 0), (17, 193), (193, 17)] {
            let (mut internal, mut internal_mixer, handle) =
                setup_latencies(false, on_voice, 0.4, key_frames, prefix_frames);
            if on_voice {
                internal.audio.set_effect_sidechain(handle, None).unwrap();
            } else {
                internal_mixer.set_effect_sidechain(handle, None).unwrap();
            }
            internal_mixer.set_latency_compensation(512).unwrap();
            program_output(&mut internal, &[64]);
            for reverse in [false, true] {
                let (mut external, mut mixer, _) = setup_latencies(reverse, on_voice, 0.4, key_frames, prefix_frames);
                mixer.set_latency_compensation(512).unwrap();
                program_output(&mut external, &[1, 7, 37, 64, 13]);
                assert_eq!(mixer.latency_compensation().state, LatencyCompensationState::Active);
                let maximum = external
                    .samples
                    .iter()
                    .zip(&internal.samples)
                    .map(|(actual, expected)| (actual - expected).abs())
                    .fold(0.0f32, f32::max);
                assert!(
                    maximum < 1e-6,
                    "voice={on_voice}, key={key_frames}, prefix={prefix_frames}, reverse={reverse}, error={maximum}"
                );
            }
        }
    }
}

#[test]
fn external_sidechain_compensation_preserves_shared_key_history_and_checkpoint_audio() {
    let (mut reference, mut mixer, _) = setup_latencies(false, true, 0.4, 17, 193);
    mixer.set_latency_compensation(512).unwrap();
    program_output(&mut reference, &[64]);
    let (mut run, mut mixer, _) = setup_latencies(true, true, 0.4, 17, 193);
    let silence = AudioClip::buffered(std::sync::Arc::from([0.0; 1024]), 48000, 2, 512, 512.0 / 48000.0);
    let voice = run
        .audio
        .play(
            &silence,
            &AudioPlayOptions {
                bus: AudioBusId::from_raw(41),
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    run.audio
        .add_effect(voice, &dynamics(Some(AudioBusId::from_raw(9))))
        .unwrap();
    mixer.set_latency_compensation(512).unwrap();
    program_output(&mut run, &[1, 7, 37, 64, 13]);
    assert_eq!(mixer.latency_compensation().state, LatencyCompensationState::Active);
    for (index, (actual, expected)) in run.samples.iter().zip(&reference.samples).enumerate() {
        assert!(
            (actual - expected).abs() < 1e-6,
            "sample={index}, {actual} != {expected}"
        );
    }
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(337);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(replay(log.clone(), &[1, 37, 211]), run.samples);
    assert_eq!(replay(log, &[4096]), run.samples);
}

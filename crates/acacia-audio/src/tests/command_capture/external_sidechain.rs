use super::*;

fn dynamics(key: Option<BusId>) -> DspEffectConfig {
    let mut config = DspEffectConfig::for_kind(DspEffectKind::MultibandDynamics).unwrap();
    if let DspEffectConfig::MultibandDynamics {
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

fn setup(reverse: bool, on_voice: bool, key_gain: f32) -> (Run, AudioMixer, EffectHandle) {
    let mut config = AudioConfig {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        buses: vec![
            BusConfig {
                name: "Program".into(),
                id: Some(41),
                ..Default::default()
            },
            BusConfig {
                name: "Key".into(),
                id: Some(9),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    if reverse {
        config.buses.reverse();
    }
    let mut run = Run::configured(config.clone());
    let mut mixer = AudioMixer::new(&run.audio, &config).unwrap();
    let mut program = None;
    for (bus, gain) in [(BusId(41), 0.4), (BusId(9), key_gain)] {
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
                &PlayOptions {
                    bus,
                    looping: true,
                    mix_matrix: Some(
                        ChannelMixMatrix::new(2, 2, vec![1.0, 0.0, 0.0, 1.0]).unwrap(),
                    ),
                    ..Default::default()
                },
            )
            .unwrap();
        if bus == BusId(41) {
            program = Some(voice);
        }
    }
    let handle = if on_voice {
        run.audio
            .add_effect(program.unwrap(), &dynamics(Some(BusId(9))))
            .unwrap()
    } else {
        mixer
            .add_effect(BusId(41), &dynamics(Some(BusId(9))))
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
        let bus = run.mixer.graph.find_bus_mut(BusId(41)).unwrap();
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
                assert_eq!(
                    actual, expected,
                    "reverse={reverse}, voice={on_voice}, sample={index}"
                );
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
        for key in [Some(BusId(41)), None, Some(BusId(9)), Some(BusId(0))] {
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
        assert!(change(&mut run, &mut mixer, handle, Some(BusId(999))).is_err());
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
        assert_eq!(effect.sidechain, Some(BusId(9)));
        assert_eq!(effect.latency_frames, 112);
        run.render(1);
        change(&mut run, &mut mixer, handle, None).unwrap();
        run.render(1);
        if let EffectTarget::Voice(voice) = handle.target {
            assert_eq!(run.audio.effect_latency_frames(handle), Some(48));
            run.audio.remove_effect(handle).unwrap();
            let gain = run
                .audio
                .add_effect(voice, &DspEffectConfig::Gain { gain_db: 0.0 })
                .unwrap();
            assert!(
                run.audio
                    .set_effect_sidechain(gain, Some(BusId(9)))
                    .is_err()
            );
        } else {
            assert_eq!(mixer.effect_latency_frames(handle), Some(48));
            mixer.remove_effect(handle).unwrap();
            let gain = mixer
                .add_effect(BusId(41), &DspEffectConfig::Gain { gain_db: 0.0 })
                .unwrap();
            assert!(mixer.set_effect_sidechain(gain, Some(BusId(9))).is_err());
        }
        assert!(change(&mut run, &mut mixer, handle, None).is_err());
    }
}

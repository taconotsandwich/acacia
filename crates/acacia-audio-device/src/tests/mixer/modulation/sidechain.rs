use super::*;

fn source(key: AudioBusId, min: f32) -> AudioModulator {
    AudioModulator::Sidechain {
        key_bus: key,
        attack_seconds: 0.0,
        release_seconds: 0.0,
        floor_db: -20.0,
        ceiling_db: 0.0,
        min,
        max: 1.0,
        inverted: false,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}

#[test]
fn bus_modulation_sidechains_have_fixed_delay_regardless_of_bus_order_or_callback_size() {
    for reverse in [false, true] {
        for target in [0, 1, 2] {
            for chunk in [1, 3, 4, 64] {
                let mut config = config();
                if reverse {
                    config.buses.reverse();
                }
                let mut h = Harness::new(config, 64);
                assert_eq!(h.mixer.modulation_latency_frames(), 4);
                h.play(AudioBusId::from_raw(9), &[0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
                let key = source(AudioBusId::from_raw(9), 0.0);
                let definition = match target {
                    0 => key,
                    1 => {
                        let gain = h
                            .mixer
                            .add_effect(AudioBusId::from_raw(1), &AudioEffectConfig::Gain { gain_db: 0.0 })
                            .unwrap();
                        key.with_target(AudioModulationTarget::EffectParameter {
                            slot: gain.slot(),
                            parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Gain, 0),
                            amount: -20.0,
                        })
                        .with_combination(AudioModulationCombination::Add)
                    }
                    _ => {
                        h.mixer.set_bus_muted(AudioBusId::from_raw(1), true).unwrap();
                        h.mixer
                            .set_send(
                                AudioBusId::from_raw(1),
                                AudioBusId::from_raw(2),
                                0.5,
                                AudioSendTap::PreFader,
                            )
                            .unwrap();
                        key.with_target(AudioModulationTarget::SendLevel {
                            bus: AudioBusId::from_raw(2),
                            tap: AudioSendTap::PreFader,
                        })
                    }
                };
                h.install(0, definition);
                let mut output = [0.0; 128];
                for block in output.chunks_mut(chunk) {
                    h.render(block);
                }
                for (frame, value) in output.iter().enumerate() {
                    let pulse = frame >= 4 && (frame - 4) % 7 == 1;
                    let expected = match target {
                        0 => f32::from(pulse),
                        1 => {
                            if pulse {
                                0.1
                            } else {
                                1.0
                            }
                        }
                        _ => {
                            if pulse {
                                0.5
                            } else {
                                0.0
                            }
                        }
                    };
                    assert!(
                        (*value - expected).abs() < 1e-5,
                        "reverse={reverse} target={target} chunk={chunk} frame={frame}: {value} != {expected}"
                    );
                }
            }
        }
    }
}

#[test]
fn bus_modulation_self_feedback_is_delayed_and_missing_keys_are_silent() {
    let render = |chunk| {
        let mut h = Harness::new(config(), 64);
        h.install(0, source(AudioBusId::from_raw(1), 0.5));
        let mut output = [0.0; 64];
        for block in output.chunks_mut(chunk) {
            h.render(block);
        }
        assert_eq!(&output[..4], &[0.5; 4]);
        let second = 0.5 + 0.5 * ((20.0 * 0.5_f32.log10() + 20.0) / 20.0);
        for value in &output[4..8] {
            close(*value, second);
        }
        assert!(
            output
                .iter()
                .all(|value| value.is_finite() && (0.5..=1.0).contains(value))
        );
        output
    };
    let expected = render(1);
    for chunk in [3, 4, 64] {
        assert_eq!(render(chunk), expected);
    }
    let mut h = Harness::new(config(), 64);
    h.install(0, source(AudioBusId::from_raw(999), 0.5));
    assert_eq!(h.samples::<8>(), [0.5; 8]);
}

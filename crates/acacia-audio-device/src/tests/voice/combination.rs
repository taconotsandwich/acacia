use super::*;
use AudioModulationCombination::{Add, Multiply, Replace};
use acacia_audio_clock::AudioAutomationPoint;
use acacia_audio_clock::AudioAutomationTarget;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_clock::FadeShape;
use acacia_audio_core::AudioRenderState;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_voice::voice::modulation::{AudioModulationTarget, AudioModulator};

fn point(value: f32) -> [AudioAutomationPoint; 1] {
    [AudioAutomationPoint {
        dsp_sample: 0,
        value,
        shape: FadeShape::Linear,
    }]
}

#[test]
fn ordered_combinations_follow_automation_and_restore_latest_effect_base() {
    for chunk in [1, 3, 64, 128] {
        let mut h = Harness::new(
            &[0.1; 4],
            true,
            vec![AudioEffectConfig::Gain { gain_db: 3.0 }],
            vec![
                gain(1.0, constant(-1.0)),
                gain(2.0, constant(1.0)).with_combination(Multiply),
            ],
        );
        let effect = h.audio.effect_handle(h.voice, 0).unwrap();
        let curve = h
            .audio
            .schedule_automation(
                AudioAutomationTarget::EffectParameter {
                    effect,
                    parameter: acacia_audio_effects::effects::params::AudioGainParam::GainDb.into(),
                },
                &point(5.0),
            )
            .unwrap();
        let mut output = [0.0; 128];
        for block in output.chunks_mut(chunk) {
            h.render(block);
        }
        assert!(output.iter().all(|value| (*value - 0.1 * db(8.0)).abs() < 1e-6));
        h.audio.cancel_automation(curve).unwrap();
        let multiply = gain(2.0, constant(1.0)).with_combination(Multiply);
        h.audio
            .apply_preset(
                h.voice,
                &AudioPreset {
                    effects: vec![AudioEffectConfig::Gain { gain_db: 3.0 }.into()],
                    modulators: vec![Some(gain(2.0, saw()).with_combination(Replace)), Some(multiply)],
                    ..Default::default()
                },
            )
            .unwrap();
        let effect = h.audio.effect_handle(h.voice, 0).unwrap();
        let curve = h
            .audio
            .schedule_automation(
                AudioAutomationTarget::EffectParameter {
                    effect,
                    parameter: acacia_audio_effects::effects::params::AudioGainParam::GainDb.into(),
                },
                &point(5.0),
            )
            .unwrap();
        for block in output.chunks_mut(chunk) {
            h.render(block);
        }
        for (frame, value) in output.iter().enumerate() {
            assert!((*value - 0.1 * db((frame % 4) as f32)).abs() < 1e-6);
        }
        h.audio.set_effect_param(effect, 0, 7.0).unwrap();
        h.audio.cancel_automation(curve).unwrap();
        h.audio
            .apply_preset(
                h.voice,
                &AudioPreset {
                    effects: vec![AudioEffectConfig::Gain { gain_db: 7.0 }.into()],
                    modulators: vec![None, Some(multiply)],
                    ..Default::default()
                },
            )
            .unwrap();
        assert!((h.sample() - 0.1 * db(14.0)).abs() < 1e-6);
        h.audio
            .apply_preset(
                h.voice,
                &AudioPreset {
                    effects: vec![AudioEffectConfig::Gain { gain_db: 7.0 }.into()],
                    ..Default::default()
                },
            )
            .unwrap();
        assert!((h.sample() - 0.1 * db(7.0)).abs() < 1e-6);
    }
}

#[test]
fn volume_combination_uses_the_base_then_clamps_after_all_slots() {
    let mut modulators = vec![Some(constant(-0.25).with_combination(Add)), Some(constant(2.0))];
    let mut h = Harness::new(&[0.1; 4], true, vec![], modulators.iter().flatten().copied().collect());
    let curve = h
        .audio
        .schedule_automation(AudioAutomationTarget::VoiceGain(h.voice), &point(0.5))
        .unwrap();
    assert!((h.sample() - 0.05).abs() < 1e-6);
    modulators.push(Some(constant(0.75).with_combination(Replace)));
    h.audio
        .apply_preset(
            h.voice,
            &AudioPreset {
                modulators: modulators.clone(),
                ..Default::default()
            },
        )
        .unwrap();
    assert!((h.sample() - 0.075).abs() < 1e-6);
    modulators.push(Some(constant(-1.0).with_combination(Add)));
    h.audio
        .apply_preset(
            h.voice,
            &AudioPreset {
                modulators: modulators.clone(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(h.sample(), 0.0);
    modulators.push(Some(constant(0.5).with_combination(Add)));
    h.audio
        .apply_preset(
            h.voice,
            &AudioPreset {
                modulators,
                ..Default::default()
            },
        )
        .unwrap();
    assert!((h.sample() - 0.025).abs() < 1e-6);
    h.audio.apply_preset(h.voice, &AudioPreset::default()).unwrap();
    assert!((h.sample() - 0.05).abs() < 1e-6);
    h.audio.cancel_automation(curve).unwrap();
    assert!((h.sample() - 0.1).abs() < 1e-6);
}

#[test]
fn zero_automated_sends_can_be_replaced_and_added_without_dividing_by_the_base() {
    for tap in [AudioSendTap::PreFader, AudioSendTap::PostFader] {
        let send = acacia_audio_voice::voice::routing::VoiceSend {
            bus: AudioBusId::MASTER,
            level: 0.25,
            tap,
        };
        let multiply = constant(2.0).with_target(AudioModulationTarget::SendLevel {
            bus: AudioBusId::MASTER,
            pre_fader: tap == AudioSendTap::PreFader,
        });
        let mut h = Harness::new(&[0.1; 4], true, vec![], vec![]);
        h.audio
            .apply_preset(
                h.voice,
                &AudioPreset {
                    sends: vec![send],
                    modulators: vec![
                        Some(
                            constant(0.25)
                                .with_target(AudioModulationTarget::SendLevel {
                                    bus: AudioBusId::MASTER,
                                    pre_fader: tap == AudioSendTap::PreFader,
                                })
                                .with_combination(Add),
                        ),
                        Some(multiply),
                    ],
                    ..Default::default()
                },
            )
            .unwrap();
        let curve = h
            .audio
            .schedule_automation(
                AudioAutomationTarget::VoiceSend {
                    voice: h.voice,
                    bus: AudioBusId::MASTER,
                    tap,
                },
                &point(0.0),
            )
            .unwrap();
        assert!((h.sample() - 0.15).abs() < 1e-6);
        h.audio.replace_automation(curve, &point(2.0)).unwrap();
        assert!((h.sample() - 0.25).abs() < 1e-6);
        h.audio
            .apply_preset(
                h.voice,
                &AudioPreset {
                    sends: vec![send],
                    modulators: vec![
                        Some(
                            constant(0.125)
                                .with_target(AudioModulationTarget::SendLevel {
                                    bus: AudioBusId::MASTER,
                                    pre_fader: tap == AudioSendTap::PreFader,
                                })
                                .with_combination(Replace),
                        ),
                        Some(multiply),
                    ],
                    ..Default::default()
                },
            )
            .unwrap();
        assert!((h.sample() - 0.125).abs() < 1e-6);
        h.audio
            .apply_preset(
                h.voice,
                &AudioPreset {
                    sends: vec![send],
                    ..Default::default()
                },
            )
            .unwrap();
        assert!((h.sample() - 0.15).abs() < 1e-6);
    }
}

#[test]
fn composed_delay_bounds_keep_the_entire_tail() {
    for chunk in [1, 3, 64] {
        let delay = |amount, source: AudioModulator, combination| {
            source
                .with_target(AudioModulationTarget::EffectParameter {
                    slot: 0,
                    parameter: acacia_audio_effects::engine::effect_parameter(
                        AudioEffectKind::Delay,
                        acacia_audio_effects::effects::Delay::TIME_MS,
                    ),
                    amount,
                })
                .with_combination(combination)
        };
        let mut h = Harness::new(
            &[1.0],
            false,
            vec![AudioEffectConfig::Delay {
                time_ms: 2.0,
                feedback: 0.0,
                mix: 1.0,
            }],
            vec![
                delay(-10.0, constant(-1.0), Replace),
                delay(5.0, constant(1.0), Add),
                delay(2.0, constant(1.0), Multiply),
            ],
        );
        let monitor = h.audio.voice_monitor(h.voice).unwrap();
        let mut output = [0.0; 64];
        for block in output.chunks_mut(chunk) {
            h.render(block);
        }
        for (frame, value) in output.iter().enumerate() {
            assert_eq!(*value, f32::from(frame == 30));
        }
        assert_eq!(monitor.read().state, AudioRenderState::Finished);
        assert_eq!(monitor.read().dsp_sample, 31);
    }
}

#[test]
fn combination_survives_authored_roundtrip_and_signed_addition_validation() {
    for combination in [Multiply, Add, Replace] {
        let original = constant(0.5).with_combination(combination);
        let text = toml::to_string(&original).unwrap();
        assert_eq!(toml::from_str::<AudioModulator>(&text).unwrap(), original);
        let signed = constant(-1.0).with_combination(combination);
        assert_eq!(signed.validate().is_ok(), combination == Add);
    }
}

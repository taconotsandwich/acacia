use super::*;
use ModulationCombination::{Add, Multiply, Replace};
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_effects::dsp::DspEffectKind;
use acacia_audio_mixer::clock::AutomationPoint;
use acacia_audio_mixer::clock::ClockAutomationTarget;
use acacia_audio_mixer::config::SendTap;
use acacia_audio_mixer::voice::fade::FadeShape;
use acacia_audio_mixer::voice::modulation::Modulator;
use acacia_audio_mixer::voice::monitor::PlaybackState;

fn point(value: f32) -> [AutomationPoint; 1] {
    [AutomationPoint {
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
            vec![DspEffectConfig::Gain { gain_db: 3.0 }],
            vec![
                gain(1.0, constant(-1.0)),
                gain(2.0, constant(1.0)).with_combination(Multiply),
            ],
        );
        let effect = h.audio.effect_handle(h.voice, 0).unwrap();
        let curve = h
            .audio
            .schedule_automation(
                ClockAutomationTarget::EffectParameter { effect, index: 0 },
                &point(5.0),
            )
            .unwrap();
        let mut output = [0.0; 128];
        for block in output.chunks_mut(chunk) {
            h.render(block);
        }
        assert!(
            output
                .iter()
                .all(|value| (*value - 0.1 * db(8.0)).abs() < 1e-6)
        );
        h.audio
            .set_modulator(h.voice, 0, Some(gain(2.0, saw()).with_combination(Replace)))
            .unwrap();
        for block in output.chunks_mut(chunk) {
            h.render(block);
        }
        for (frame, value) in output.iter().enumerate() {
            assert!((*value - 0.1 * db((frame % 4) as f32)).abs() < 1e-6);
        }
        h.audio.set_effect_param(effect, 0, 7.0).unwrap();
        h.audio.cancel_automation(curve).unwrap();
        h.audio.set_modulator(h.voice, 0, None).unwrap();
        assert!((h.sample() - 0.1 * db(14.0)).abs() < 1e-6);
        h.audio.set_modulator(h.voice, 1, None).unwrap();
        assert!((h.sample() - 0.1 * db(7.0)).abs() < 1e-6);
    }
}

#[test]
fn volume_combination_uses_the_base_then_clamps_after_all_slots() {
    let mut h = Harness::new(
        &[0.1; 4],
        true,
        vec![],
        vec![
            Modulator::volume(constant(-0.25)).with_combination(Add),
            Modulator::volume(constant(2.0)),
        ],
    );
    let curve = h
        .audio
        .schedule_automation(ClockAutomationTarget::VoiceGain(h.voice), &point(0.5))
        .unwrap();
    assert!((h.sample() - 0.05).abs() < 1e-6);
    h.audio
        .set_modulator(
            h.voice,
            2,
            Some(Modulator::volume(constant(0.75)).with_combination(Replace)),
        )
        .unwrap();
    assert!((h.sample() - 0.075).abs() < 1e-6);
    h.audio
        .set_modulator(
            h.voice,
            3,
            Some(Modulator::volume(constant(-1.0)).with_combination(Add)),
        )
        .unwrap();
    assert_eq!(h.sample(), 0.0);
    h.audio
        .set_modulator(
            h.voice,
            4,
            Some(Modulator::volume(constant(0.5)).with_combination(Add)),
        )
        .unwrap();
    assert!((h.sample() - 0.025).abs() < 1e-6);
    for slot in 0..5 {
        h.audio.set_modulator(h.voice, slot, None).unwrap();
    }
    assert!((h.sample() - 0.05).abs() < 1e-6);
    h.audio.cancel_automation(curve).unwrap();
    assert!((h.sample() - 0.1).abs() < 1e-6);
}

#[test]
fn zero_automated_sends_can_be_replaced_and_added_without_dividing_by_the_base() {
    for tap in [SendTap::PreFader, SendTap::PostFader] {
        let mut h = Harness::new(
            &[0.1; 4],
            true,
            vec![],
            vec![
                Modulator::send(BusId(0), tap, constant(0.25)).with_combination(Add),
                Modulator::send(BusId(0), tap, constant(2.0)),
            ],
        );
        h.audio.set_send(h.voice, BusId(0), 0.25, tap).unwrap();
        let curve = h
            .audio
            .schedule_automation(
                ClockAutomationTarget::VoiceSend {
                    voice: h.voice,
                    bus: BusId(0),
                    tap,
                },
                &point(0.0),
            )
            .unwrap();
        assert!((h.sample() - 0.15).abs() < 1e-6);
        h.audio.replace_automation(curve, &point(2.0)).unwrap();
        assert!((h.sample() - 0.25).abs() < 1e-6);
        h.audio
            .set_modulator(
                h.voice,
                0,
                Some(Modulator::send(BusId(0), tap, constant(0.125)).with_combination(Replace)),
            )
            .unwrap();
        assert!((h.sample() - 0.125).abs() < 1e-6);
        for slot in 0..2 {
            h.audio.set_modulator(h.voice, slot, None).unwrap();
        }
        assert!((h.sample() - 0.15).abs() < 1e-6);
    }
}

#[test]
fn composed_delay_bounds_keep_the_entire_tail() {
    for chunk in [1, 3, 64] {
        let delay = |amount, source, combination| {
            Modulator::effect_parameter(
                0,
                DspEffectKind::Delay,
                acacia_audio_effects::dsp::Delay::TIME_MS,
                amount,
                source,
            )
            .with_combination(combination)
        };
        let mut h = Harness::new(
            &[1.0],
            false,
            vec![DspEffectConfig::Delay {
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
        assert_eq!(monitor.read().state, PlaybackState::Finished);
        assert_eq!(monitor.read().dsp_sample, 31);
    }
}

#[test]
fn combination_survives_authored_roundtrip_and_signed_addition_validation() {
    for combination in [Multiply, Add, Replace] {
        let original = Modulator::volume(constant(0.5)).with_combination(combination);
        let text = toml::to_string(&original).unwrap();
        assert_eq!(toml::from_str::<Modulator>(&text).unwrap(), original);
        let signed = Modulator::volume(constant(-1.0)).with_combination(combination);
        assert_eq!(signed.validate().is_ok(), combination == Add);
    }
}

use super::*;
use crate::AudioEffectInternal as _;
use crate::clock::AudioAutomationPoint;
use acacia_audio_core::AudioMemory;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_effects::CurveShape;

fn points(values: &[f32]) -> Vec<AudioAutomationPoint> {
    values
        .iter()
        .enumerate()
        .map(|(index, &value)| AudioAutomationPoint {
            dsp_sample: index as u64,
            value,
            shape: CurveShape::Linear,
        })
        .collect()
}

fn assert_range(target: AudioAutomationTarget, admitted: &[f32], refused: &[f32]) {
    let memory = AudioMemory::default();
    assert!(
        crate::engine::validate_automation_points(target, &points(admitted)).is_ok(),
        "{target:?}"
    );
    let curve = AutomationCurve::new(&points(admitted), &memory).unwrap();
    assert!(
        AudioAutomationValidationInternal::validate(target, &curve).is_ok(),
        "{target:?}"
    );
    for &value in refused {
        assert!(
            matches!(
                crate::engine::validate_automation_points(target, &points(&[0.0, value])),
                Err(AudioError::InvalidParameter {
                    name: "automation points",
                    ..
                })
            ),
            "{target:?} {value}"
        );
        if value.is_finite() {
            let curve = AutomationCurve::new(&points(&[value]), &memory).unwrap();
            assert!(
                AudioAutomationValidationInternal::validate(target, &curve).is_err(),
                "{target:?} {value}"
            );
        }
    }
}

#[test]
fn each_target_admits_its_own_value_range() {
    let (voice, bus) = (AudioVoiceId::from_raw(1), AudioBusId::from_raw(2));
    let gains = [
        AudioAutomationTarget::VoiceGain(voice),
        AudioAutomationTarget::BusGain(bus),
        AudioAutomationTarget::VoiceSend {
            voice,
            bus,
            tap: AudioSendTap::PostFader,
        },
        AudioAutomationTarget::BusSend {
            source: bus,
            destination: AudioBusId::from_raw(3),
            tap: AudioSendTap::PreFader,
        },
    ];
    for target in gains {
        assert_range(target, &[0.0, 1.0, f32::MAX], &[-0.001, f32::NAN]);
    }
    assert_range(AudioAutomationTarget::VoicePan(voice), &[-1.0, 0.0, 1.0], &[-1.5, 1.5]);
    assert_range(
        AudioAutomationTarget::VoiceTransposition(voice),
        &[-24.0, 0.0, 24.0],
        &[-24.5, 24.5],
    );
    let effect = AudioEffect::from_parts(AudioEffectTargetKind::Bus(bus), 0, 1);
    assert_range(
        AudioAutomationTarget::EffectParameter {
            effect,
            parameter: acacia_audio_effects::effects::params::AudioGainParam::GainDb.into(),
        },
        &[-1.0e6, 0.0, 1.0e6],
        &[f32::NAN, f32::INFINITY],
    );
}

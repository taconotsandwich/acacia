//! Bus and effect automation: a handle reads and edits its curve only while
//! it is the target's live handle, cancelling sends an empty curve and
//! retires the handle, and a lookahead that changes latency is never
//! automated.

use super::*;
use crate::control::effect_control::EffectControlInternal;
use crate::fixture::MixerFixture;
use acacia_audio_core::AudioBusId;
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::effects::params::{AudioGateParam, AudioLimiterParam, AudioMultibandDynamicsParam};
use acacia_audio_effects::effects::{AudioEffectConfig, AudioEffectKind};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_source_graph::MixerHost;

fn controls() -> (AudioMixer<MixerHost>, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let fixture = MixerFixture::new(sender, &config);
    (AudioMixer::new(fixture.parts(), &config).unwrap(), receiver)
}

fn point(dsp_sample: u64, value: f32) -> AudioAutomationPoint {
    AudioAutomationPoint {
        dsp_sample,
        value,
        shape: CurveShape::Linear,
    }
}

const LOOKAHEAD_REFUSAL: &str = "latency-changing lookahead requires a prepared routing update";

#[test]
fn only_the_live_handle_reads_and_edits_its_curve() {
    let (mut mixer, receiver) = controls();
    let target = AudioAutomationTarget::BusGain(AudioBusId::MASTER);
    let first = mixer
        .schedule_automation(target, &[point(0, 1.0), point(480, 0.5)])
        .unwrap();
    assert_eq!(
        mixer.automation_points(first).unwrap(),
        [point(0, 1.0), point(480, 0.5)]
    );
    mixer.add_automation_point(first, point(960, 0.25)).unwrap();
    mixer.remove_automation_points(first, 400..=500).unwrap();
    assert_eq!(
        mixer.automation_points(first).unwrap(),
        [point(0, 1.0), point(960, 0.25)]
    );
    let second = mixer.schedule_automation(target, &[point(0, 0.75)]).unwrap();
    assert!(mixer.automation_points(first).is_err());
    assert!(mixer.replace_automation(first, &[point(0, 0.1)]).is_err());
    assert!(mixer.add_automation_point(first, point(10, 0.1)).is_err());
    assert!(mixer.remove_automation_points(first, 0..=10).is_err());
    assert!(mixer.cancel_automation(first).is_err());
    assert_eq!(mixer.automation_points(second).unwrap(), [point(0, 0.75)]);
    assert_eq!(receiver.try_iter().count(), 4);
}

#[test]
fn cancelling_sends_an_empty_curve_and_retires_the_handle() {
    let (mut mixer, receiver) = controls();
    let target = AudioAutomationTarget::BusGain(AudioBusId::MASTER);
    let handle = mixer.schedule_automation(target, &[point(0, 0.5)]).unwrap();
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetAutomation { target: sent, curve, .. })
            if sent == target && curve.points() == [point(0, 0.5)]
    ));
    mixer.cancel_automation(handle).unwrap();
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetAutomation { target: sent, curve, .. })
            if sent == target && curve.points().is_empty()
    ));
    assert!(mixer.automation_points(handle).is_err());
    assert!(mixer.cancel_automation(handle).is_err());
    assert!(receiver.is_empty());
}

#[test]
fn latency_changing_lookahead_is_never_automated() {
    let (mut mixer, receiver) = controls();
    let limiter = mixer
        .add_effect(
            AudioBusId::MASTER,
            &AudioEffectConfig::for_kind(AudioEffectKind::Limiter).unwrap(),
        )
        .unwrap();
    let multiband = mixer
        .add_effect(
            AudioBusId::MASTER,
            &AudioEffectConfig::for_kind(AudioEffectKind::MultibandDynamics).unwrap(),
        )
        .unwrap();
    receiver.try_iter().for_each(drop);
    for (effect, parameter) in [
        (limiter, AudioLimiterParam::LookaheadMs.into()),
        (multiband, AudioMultibandDynamicsParam::LookaheadMs.into()),
    ] {
        assert!(matches!(
            mixer.schedule_automation(
                AudioAutomationTarget::EffectParameter { effect, parameter },
                &[point(0, 1.0)],
            ),
            Err(AudioError::InvalidParameter {
                name: "automation",
                reason: LOOKAHEAD_REFUSAL,
            })
        ));
    }
    assert!(receiver.is_empty());
    let ceiling = mixer
        .schedule_automation(
            AudioAutomationTarget::EffectParameter {
                effect: limiter,
                parameter: AudioLimiterParam::CeilingDb.into(),
            },
            &[point(0, -6.0)],
        )
        .unwrap();
    assert_eq!(mixer.automation_points(ceiling).unwrap(), [point(0, -6.0)]);
}

#[test]
fn effect_control_reports_float_bounds_for_automation_except_lookahead() {
    let (mut mixer, _receiver) = controls();
    let limiter = mixer
        .add_effect(
            AudioBusId::MASTER,
            &AudioEffectConfig::for_kind(AudioEffectKind::Limiter).unwrap(),
        )
        .unwrap();
    let control = mixer.effect(limiter).unwrap();
    assert_eq!(
        EffectControlInternal::automation_bounds(control, AudioLimiterParam::CeilingDb.into()).unwrap(),
        (-24.0, 0.0)
    );
    assert_eq!(
        EffectControlInternal::automation_bounds(control, AudioLimiterParam::ReleaseMs.into()).unwrap(),
        (0.0, 2000.0)
    );
    assert!(matches!(
        EffectControlInternal::automation_bounds(control, AudioLimiterParam::LookaheadMs.into()),
        Err(AudioError::InvalidParameter {
            reason: LOOKAHEAD_REFUSAL,
            ..
        })
    ));
    let of_another_kind = AudioGateParam::ThresholdDb.into();
    assert!(EffectControlInternal::automation_bounds(control, of_another_kind).is_err());
}

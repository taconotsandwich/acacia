//! Bus presets: a preset without assets installs at once, replaces a
//! preset still loading and cancels the bus's impulse loads, and a preset
//! keeps the automation of every send it leaves in place.

use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_clock::{AudioAutomationPoint, AudioAutomationTarget, AudioSendTap};
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_source_graph::MixerHost;
use acacia_audio_voice::voice::preset::AudioPreset;
use acacia_audio_voice::voice::routing::VoiceSend;

fn bus(name: &str, effects: Vec<AudioEffectConfig>) -> AudioBusConfig {
    AudioBusConfig {
        name: name.into(),
        effects,
        ..Default::default()
    }
}

fn controls(buses: Vec<AudioBusConfig>) -> (AudioMixer<MixerHost>, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings {
        buses,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let fixture = MixerFixture::new(sender, &config);
    (AudioMixer::new(fixture.parts(), &config).unwrap(), receiver)
}

#[cfg(feature = "convolution")]
fn gain() -> AudioPreset {
    AudioPreset {
        effects: vec![AudioEffectConfig::Gain { gain_db: -6.0 }.into()],
        ..Default::default()
    }
}

#[cfg(feature = "convolution")]
fn convolution(ir: &str) -> AudioEffectConfig {
    AudioEffectConfig::ConvolutionReverb {
        ir: ir.into(),
        mix: 1.0,
        gain_db: 0.0,
    }
}

fn point(dsp_sample: u64, value: f32) -> AudioAutomationPoint {
    AudioAutomationPoint {
        dsp_sample,
        value,
        shape: CurveShape::Linear,
    }
}

#[cfg(feature = "convolution")]
#[test]
fn a_preset_without_assets_installs_at_once_and_cancels_the_bus_impulse_loads() {
    let (mut mixer, receiver) = controls(vec![
        bus("dry", vec![convolution("room")]),
        bus("wet", vec![convolution("hall")]),
    ]);
    let dry = mixer.find_bus("dry").unwrap();
    let wet = mixer.find_bus("wet").unwrap();
    mixer.apply_preset(dry, &gain()).unwrap();
    assert_eq!(mixer.preset_load_state(dry), Some(&AudioEffectLoadState::Ready));
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusPreset { bus, .. }) if bus == dry
    ));
    assert!(receiver.is_empty());
    let installed = mixer.effect_handle(dry, 0).unwrap();
    assert_eq!(mixer.effect_kind(installed), Some(AudioEffectKind::Gain));
    let mut requested = Vec::new();
    mixer.update_impulse_responses(|path| {
        requested.push(path.to_owned());
        Err(AudioError::Decode("still loading".into()))
    });
    assert_eq!(requested, ["hall"]);
    assert_eq!(mixer.effect(installed).unwrap().load_state, AudioEffectLoadState::Ready);
    let reverb = mixer.effect_handle(wet, 0).unwrap();
    assert!(matches!(
        mixer.effect(reverb).unwrap().load_state,
        AudioEffectLoadState::Failed(_)
    ));
}

#[cfg(feature = "convolution")]
#[test]
fn a_preset_without_assets_replaces_one_still_loading() {
    let (mut mixer, receiver) = controls(vec![bus("dry", Vec::new())]);
    let dry = mixer.find_bus("dry").unwrap();
    let room = AudioPreset {
        effects: vec![convolution("room").into()],
        ..Default::default()
    };
    mixer.apply_preset(dry, &room).unwrap();
    assert_eq!(mixer.preset_load_state(dry), Some(&AudioEffectLoadState::Loading));
    assert!(receiver.is_empty());
    mixer.apply_preset(dry, &gain()).unwrap();
    assert_eq!(mixer.preset_load_state(dry), Some(&AudioEffectLoadState::Ready));
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusPreset { bus, .. }) if bus == dry
    ));
    mixer.update_impulse_responses(|_| panic!("the replaced preset must not load its impulse"));
    assert!(receiver.is_empty());
    let installed = mixer.effect_handle(dry, 0).unwrap();
    assert_eq!(mixer.effect_kind(installed), Some(AudioEffectKind::Gain));
}

#[test]
fn a_preset_keeps_the_automation_of_sends_it_leaves_in_place() {
    let (mut mixer, receiver) = controls(vec![
        bus("dry", Vec::new()),
        bus("wet", Vec::new()),
        bus("other", Vec::new()),
    ]);
    let dry = mixer.find_bus("dry").unwrap();
    let wet = mixer.find_bus("wet").unwrap();
    let other = mixer.find_bus("other").unwrap();
    mixer.set_send(dry, wet, 0.25, AudioSendTap::PostFader).unwrap();
    mixer.set_send(other, wet, 0.5, AudioSendTap::PostFader).unwrap();
    let into_wet = |source| AudioAutomationTarget::BusSend {
        source,
        destination: wet,
        tap: AudioSendTap::PostFader,
    };
    let dry_send = mixer.schedule_automation(into_wet(dry), &[point(0, 0.5)]).unwrap();
    let other_send = mixer.schedule_automation(into_wet(other), &[point(0, 0.75)]).unwrap();
    let mut preset = AudioPreset {
        sends: vec![VoiceSend {
            bus: wet,
            level: 0.5,
            tap: AudioSendTap::PostFader,
        }],
        ..Default::default()
    };
    mixer.apply_preset(dry, &preset).unwrap();
    assert_eq!(mixer.send_level(dry, wet, AudioSendTap::PostFader), Some(0.5));
    assert_eq!(mixer.automation_points(dry_send).unwrap(), [point(0, 0.5)]);
    assert_eq!(mixer.automation_points(other_send).unwrap(), [point(0, 0.75)]);
    preset.sends[0].tap = AudioSendTap::PreFader;
    mixer.apply_preset(dry, &preset).unwrap();
    assert_eq!(mixer.send_level(dry, wet, AudioSendTap::PreFader), Some(0.5));
    assert!(mixer.automation_points(dry_send).is_err());
    assert_eq!(mixer.automation_points(other_send).unwrap(), [point(0, 0.75)]);
    assert_eq!(receiver.try_iter().count(), 6);
}

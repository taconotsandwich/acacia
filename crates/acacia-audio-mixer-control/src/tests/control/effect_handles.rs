use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioMixerSettings;

#[test]
fn handles_do_not_survive_runtime_recreation_or_effect_replacement() {
    let mut config = AudioMixerSettings::default();
    config.master.effects = vec![AudioEffectConfig::Gain { gain_db: 0.0 }];
    let (tx, rx) = crossbeam_channel::bounded(8);
    let fixture = MixerFixture::new(tx, &config);
    let mut first = AudioMixer::new(fixture.parts(), &config).unwrap();
    let initial = first.effect_handle(AudioBusId::MASTER, 0).unwrap();
    assert_ne!(initial.generation(), 0);
    let mut recreated = AudioMixer::new(fixture.parts(), &config).unwrap();
    let current = recreated.effect_handle(AudioBusId::MASTER, 0).unwrap();
    assert_ne!(initial.generation(), current.generation());
    assert!(recreated.set_effect_param(initial, 0, -12.0).is_err());
    assert!(recreated.set_effect_bypass(initial, true).is_err());
    assert!(recreated.remove_effect(initial).is_err());
    assert!(recreated.effect_cost(initial).is_none());
    assert!(recreated.reset_effect_cost(initial).is_err());
    let before = recreated.effect_cost(current).unwrap().window;
    recreated.reset_effect_cost(current).unwrap();
    assert_eq!(recreated.effect_cost(current).unwrap().window, before + 1);
    assert!(rx.try_recv().is_err());
    assert_eq!(
        recreated
            .effect_param(current, 0)
            .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
        Some(0.0)
    );

    first
        .set_effect(AudioBusId::MASTER, 0, Some(&AudioEffectConfig::Pan { pan: 0.0 }))
        .unwrap();
    let replacement = first.effect_handle(AudioBusId::MASTER, 0).unwrap();
    assert_ne!(replacement.generation(), initial.generation());
    assert!(first.set_effect_param(initial, 0, -12.0).is_err());
    assert!(first.remove_effect(initial).is_err());
    assert_eq!(
        first
            .effect_param(replacement, 0)
            .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
        Some(0.0)
    );
    assert!(matches!(rx.try_recv(), Ok(AudioCommand::SetBusEffect { .. })));
    assert!(rx.try_recv().is_err());
}

#[test]
fn bus_effect_latency_sums_the_slots_that_are_not_bypassed() {
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(8);
    let fixture = MixerFixture::new(tx, &config);
    let mut mixer = AudioMixer::new(fixture.parts(), &config).unwrap();
    assert_eq!(mixer.bus_effect_latency_frames(AudioBusId::MASTER), Some(0));
    let limiter = AudioEffectConfig::for_kind(AudioEffectKind::Limiter).unwrap();
    let first = mixer.add_effect(AudioBusId::MASTER, &limiter).unwrap();
    let gain = mixer
        .add_effect(AudioBusId::MASTER, &AudioEffectConfig::Gain { gain_db: 0.0 })
        .unwrap();
    let second = mixer.add_effect(AudioBusId::MASTER, &limiter).unwrap();
    let lookahead = mixer.effect_latency_frames(first).unwrap();
    assert!(lookahead > 0);
    assert_eq!(mixer.effect_latency_frames(gain), Some(0));
    assert_eq!(mixer.effect_latency_frames(second), Some(lookahead));
    assert_eq!(mixer.bus_effect_latency_frames(AudioBusId::MASTER), Some(2 * lookahead));
    mixer.set_effect_bypass(first, true).unwrap();
    assert_eq!(mixer.effect_latency_frames(first), Some(0));
    assert_eq!(mixer.bus_effect_latency_frames(AudioBusId::MASTER), Some(lookahead));
    assert_eq!(mixer.bus_effect_latency_frames(AudioBusId::from_raw(99)), None);
}

#[test]
fn effect_positions_follow_moves_and_forget_removed_effects() {
    let config = AudioMixerSettings::default();
    let (tx, rx) = crossbeam_channel::bounded(8);
    let fixture = MixerFixture::new(tx, &config);
    let mut mixer = AudioMixer::new(fixture.parts(), &config).unwrap();
    let gain = mixer
        .add_effect(AudioBusId::MASTER, &AudioEffectConfig::Gain { gain_db: 0.0 })
        .unwrap();
    let pan = mixer
        .add_effect(AudioBusId::MASTER, &AudioEffectConfig::Pan { pan: 0.0 })
        .unwrap();
    assert_eq!(
        (mixer.effect_position(gain), mixer.effect_position(pan)),
        (Some(0), Some(1))
    );
    mixer.move_effect(pan, 0).unwrap();
    assert_eq!(
        (mixer.effect_position(gain), mixer.effect_position(pan)),
        (Some(1), Some(0))
    );
    mixer.remove_effect(pan).unwrap();
    assert_eq!(
        (mixer.effect_position(gain), mixer.effect_position(pan)),
        (Some(0), None)
    );
    assert_eq!(rx.try_iter().count(), 4);
}

#[test]
fn resetting_costs_opens_a_new_window_for_every_bus_and_effect() {
    let config = AudioMixerSettings {
        buses: vec![acacia_audio_mixer::config::AudioBusConfig {
            name: "Voice".into(),
            effects: vec![AudioEffectConfig::Gain { gain_db: 0.0 }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(8);
    let fixture = MixerFixture::new(tx, &config);
    let mixer = AudioMixer::new(fixture.parts(), &config).unwrap();
    let voice = mixer.find_bus("Voice").unwrap();
    let effect = mixer.effect_handle(voice, 0).unwrap();
    let windows = |mixer: &AudioMixer<_>| {
        let cost = |bus| mixer.bus(bus).unwrap().cost();
        [
            cost(AudioBusId::MASTER).exclusive.window,
            cost(AudioBusId::MASTER).inclusive.window,
            cost(voice).exclusive.window,
            cost(voice).inclusive.window,
            mixer.effect_cost(effect).unwrap().window,
        ]
    };
    let before = windows(&mixer);
    mixer.reset_costs();
    assert_eq!(windows(&mixer), before.map(|window| window + 1));
    assert!(rx.is_empty());
}

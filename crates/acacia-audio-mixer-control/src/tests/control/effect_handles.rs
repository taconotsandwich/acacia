use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioConfig;

#[test]
fn handles_do_not_survive_runtime_recreation_or_effect_replacement() {
    let mut config = AudioConfig::default();
    config.master.effects = vec![DspEffectConfig::Gain { gain_db: 0.0 }];
    let (tx, rx) = crossbeam_channel::bounded(8);
    let fixture = MixerFixture::new(tx, &config);
    let mut first = AudioMixer::new(fixture.parts(), &config).unwrap();
    let initial = first.effect_handle(BusId(0), 0).unwrap();
    assert_ne!(initial.generation, 0);
    let mut recreated = AudioMixer::new(fixture.parts(), &config).unwrap();
    let current = recreated.effect_handle(BusId(0), 0).unwrap();
    assert_ne!(initial.generation, current.generation);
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
            .and_then(|value| value.float()),
        Some(0.0)
    );

    first
        .set_effect(BusId(0), 0, Some(&DspEffectConfig::Pan { pan: 0.0 }))
        .unwrap();
    let replacement = first.effect_handle(BusId(0), 0).unwrap();
    assert_ne!(replacement.generation, initial.generation);
    assert!(first.set_effect_param(initial, 0, -12.0).is_err());
    assert!(first.remove_effect(initial).is_err());
    assert_eq!(
        first
            .effect_param(replacement, 0)
            .and_then(|value| value.float()),
        Some(0.0)
    );
    assert!(matches!(
        rx.try_recv(),
        Ok(AudioCommand::SetBusEffect { .. })
    ));
    assert!(rx.try_recv().is_err());
}

use super::*;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_effects::{effects::AudioEffectParameterShape, effects::AudioEffectParameterValue};
use acacia_audio_mixer::{command::AudioCommand, state::options::AudioPlayOptions};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use acacia_audio_mixer_control::test_effect::TypedEffect;

#[test]
fn typed_updates_render_without_allocation_and_reclaim_data_off_thread() {
    let (mut h, _audio) = harness(AudioSpeakerLayout::mono());
    let effect = h
        .mixer
        .add_custom_effect(MASTER, |_, _, _| Box::new(TypedEffect::new()))
        .unwrap();
    assert_eq!(h.render(), 1.0);
    h.mixer.set_effect_param(effect, 0, 0.5).unwrap();
    h.mixer.set_effect_param(effect, 1, 99).unwrap();
    let mut bytes = [3, 7];
    h.mixer.set_effect_param(effect, 3, bytes.as_slice()).unwrap();
    bytes.fill(0);
    assert_eq!(
        h.mixer.effect_param(effect, 1),
        Some(AudioEffectParameterValue::Integer(4))
    );
    assert_eq!(h.mixer.effect_param(effect, 3), Some((&[3, 7][..]).into()));
    let operations = measure_memory_operations(|| assert_eq!(h.render(), 6.0));
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(h.engine.drain_reclaims(), 1);
    h.mixer.set_effect_param(effect, 2, false).unwrap();
    assert_eq!(h.render(), 0.0);
    h.mixer.set_effect_bypass(effect, true).unwrap();
    assert_eq!(h.render(), 1.0);
    h.mixer.set_effect_param(effect, 3, &[9][..]).unwrap();
    h.mixer.remove_effect(effect).unwrap();
    let operations = measure_memory_operations(|| assert_eq!(h.render(), 1.0));
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(h.engine.drain_reclaims(), 2);
}

#[test]
fn types_bounds_and_queue_failure_preserve_the_last_accepted_value() {
    let (mut h, _audio) = harness(AudioSpeakerLayout::mono());
    let effect = h
        .mixer
        .add_custom_effect(MASTER, |_, _, _| Box::new(TypedEffect::new()))
        .unwrap();
    h.drain();
    let invalid_values: [(usize, AudioEffectParameterValue<'_>); 5] = [
        (0, 1.into()),
        (1, 1.0.into()),
        (2, 1.into()),
        (3, true.into()),
        (0, f32::NAN.into()),
    ];
    for (index, value) in invalid_values {
        assert!(h.mixer.set_effect_param(effect, index, value).is_err());
    }
    assert!(h.mixer.set_effect_param(effect, 3, &[0; 17][..]).is_err());
    for _ in 0..32 {
        h.mixer.set_effect_param(effect, 1, 2).unwrap();
    }
    assert!(matches!(
        h.mixer.set_effect_param(effect, 3, &[2][..]),
        Err(acacia_audio_core::AudioError::CommandQueueFull)
    ));
    assert_eq!(h.mixer.effect_param(effect, 3), Some((&[1][..]).into()));
    assert_eq!(h.render(), 2.0);
    h.mixer.set_effect_param(effect, 3, &[][..]).unwrap();
    assert_eq!(h.render(), 0.0);
}

#[test]
fn snapshots_touch_float_parameters_only_and_restore_their_base() {
    let (mut h, _audio) = harness(AudioSpeakerLayout::mono());
    let effect = h
        .mixer
        .add_custom_effect(MASTER, |_, _, _| Box::new(TypedEffect::new()))
        .unwrap();
    h.mixer.set_effect_param(effect, 1, 2).unwrap();
    h.mixer.register_snapshot(&override_gain(0.5)).unwrap();
    h.mixer.activate_snapshot("override", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    assert_eq!(h.render(), 1.0);
    h.mixer.set_effect_param(effect, 3, &[3][..]).unwrap();
    assert_eq!(h.render(), 3.0);
    let mut invalid = override_gain(0.5);
    for index in 1..4 {
        invalid.effect_params[0].2 = index;
        assert!(h.mixer.register_snapshot(&invalid).is_err());
    }
    h.mixer.deactivate_snapshot("override", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    assert_eq!(h.render(), 6.0);
}

#[test]
fn malformed_descriptors_and_mismatched_initial_values_fail_before_installation() {
    let (mut h, _audio) = harness(AudioSpeakerLayout::mono());
    for index in 0..5 {
        let mut effect = TypedEffect::new();
        match index {
            0 => {
                effect.parameters[0].shape = AudioEffectParameterShape::Float {
                    min: 4.0,
                    max: 1.0,
                    default: 2.0,
                }
            }
            1 => effect.parameters[1].name = "gain".into(),
            2 => effect.parameters[3] = acacia_audio_effects::engine::data_parameter("curve", 65_537, &[]),
            3 => effect.values[1] = 1.0.into(),
            _ => effect.values[1] = 9.into(),
        }
        assert!(h.mixer.add_custom_effect(MASTER, |_, _, _| Box::new(effect)).is_err());
        assert_eq!(h.mixer.effect_count(MASTER).unwrap(), 0);
        assert!(h.receiver.is_empty());
    }
}

#[test]
fn a_data_command_for_a_finished_voice_is_still_reclaimed_off_thread() {
    let config = config();
    let (sender, receiver) = crossbeam_channel::bounded(32);
    let mut audio = AudioState::new(sender, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let clip = AudioClip::buffered(Arc::from([1.0]), 1_000, 1, 1, 0.001);
    let voice = audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    let effect = audio
        .add_custom_effect(voice, |_, _, _| Box::new(TypedEffect::new()))
        .unwrap();
    while let Ok(command) = receiver.try_recv() {
        engine.apply_command(command).unwrap();
    }
    audio.set_effect_param(effect, 1, 3).unwrap();
    audio.set_effect_param(effect, 3, &[2][..]).unwrap();
    assert_eq!(
        audio.effect_param(effect, 1),
        Some(AudioEffectParameterValue::Integer(3))
    );
    let mut output = [0.0; 1];
    let operations = measure_memory_operations(|| {
        while let Ok(command) = receiver.try_recv() {
            engine.apply_command(command).unwrap();
        }
        engine.render(&mut output, 1, 1, 1_000);
    });
    assert_eq!(output, [6.0]);
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    engine.drain_reclaims();
    let command = AudioCommand::SetVoiceEffectParam {
        voice_id: voice,
        slot: 0,
        index: 3,
        value: acacia_audio_effects::PreparedAudioEffectParameterValue::new(
            &AudioEffectParameterValue::from(&[4][..]),
            &audio.memory(),
        )
        .unwrap(),
    };
    let operations = measure_memory_operations(|| engine.apply_command(command).unwrap());
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(engine.drain_reclaims(), 1);
}

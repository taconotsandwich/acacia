use acacia_audio::{AudioCommand, AudioEffectKind, AudioMixer, AudioMixerSettings, engine::AudioState};
use acacia_audio_effects::effects::MultibandDynamics;
use acacia_audio_ffi::ffi_types::FfiAudioEffectHandle;
use acacia_audio_ffi::*;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_ecs::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::support::{kept, param};

#[test]
fn multiband_is_constructed_and_edited_through_the_shared_effect_abi() {
    let config = AudioMixerSettings {
        sample_rate: 48_000,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(32);
    let audio = AudioState::new(tx, &config);
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    world.insert_resource(audio.into_audio());
    let blank = FfiAudioEffectHandle {
        generation: 0,
        target_id: 0,
        slot: 0,
        target_kind: 0,
    };
    enter_world(&mut world, |_| {
        let (status, handle) = kept(blank, |out| {
            acacia_audio_bus_add_effect(0, AudioEffectKind::MultibandDynamics as u8, out)
        });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_audio_effect_get_kind(handle), 25);
        let AudioCommand::SetBusEffect {
            effect: Some(mut effect),
            ..
        } = rx.recv().unwrap()
        else {
            panic!("multiband effect construction command");
        };
        for (index, known) in MultibandDynamics::PARAMS.iter().enumerate() {
            assert_eq!(
                acacia_audio_effect_get_param(handle, param(AudioEffectKind::MultibandDynamics, index)),
                acacia_audio_effects::engine::float_bounds(known).unwrap().2
            );
        }
        assert_eq!(
            acacia_audio_effect_set_param(
                handle,
                param(AudioEffectKind::MultibandDynamics, MultibandDynamics::HIGH_GAIN_DB),
                -9.0
            ),
            StatusCode::Ok
        );
        let AudioCommand::SetBusEffectParam { index, value, .. } = rx.recv().unwrap() else {
            panic!("high band parameter command");
        };
        assert!(effect.set_param(index, value.borrowed()));
        assert_eq!(
            effect
                .effect()
                .param(MultibandDynamics::HIGH_GAIN_DB)
                .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
            Some(-9.0)
        );
        assert_eq!(
            acacia_audio_effect_get_param(handle, param(AudioEffectKind::MultibandDynamics, 22)),
            -9.0
        );
        assert_eq!(
            acacia_audio_effect_set_param(
                handle,
                param(AudioEffectKind::MultibandDynamics, MultibandDynamics::LOOKAHEAD_MS),
                5.0
            ),
            StatusCode::Ok
        );
        let AudioCommand::SetBusEffectParam { index, value, .. } = rx.recv().unwrap() else {
            panic!("lookahead parameter command");
        };
        assert!(effect.set_param(index, value.borrowed()));
        assert_eq!(effect.effect().latency_frames(), 240);
        assert_eq!(
            acacia_audio_effect_get_param(
                handle,
                param(AudioEffectKind::MultibandDynamics, MultibandDynamics::LOOKAHEAD_MS)
            ),
            5.0
        );
        assert_eq!(
            acacia_audio_effect_set_param(
                handle,
                param(AudioEffectKind::MultibandDynamics, MultibandDynamics::PARAMS.len()),
                0.0
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_effect_set_bypass(handle, 1), StatusCode::Ok);
        assert_eq!(acacia_audio_effect_get_bypass(handle), 1);
        assert_eq!(acacia_audio_effect_remove(handle), StatusCode::Ok);
        assert_eq!(
            acacia_audio_effect_set_param(handle, param(AudioEffectKind::MultibandDynamics, 22), 0.0),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

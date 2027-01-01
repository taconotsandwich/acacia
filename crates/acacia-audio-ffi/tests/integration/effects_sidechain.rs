use super::*;
use acacia_audio_core::engine::AudioClipInternal;

/// Reads the detector route into a slot that starts at 123.
fn sidechain(effect: FfiAudioEffectHandle) -> (i32, u32) {
    let mut key = 123;
    let found = acacia_audio_effect_get_sidechain(effect, Out::from(&mut key));
    (found, key)
}

#[test]
fn external_sidechain_controls_round_trip_both_owners_and_preserve_failed_outputs() {
    let config = AudioMixerSettings::default();
    let (tx, rx) = crossbeam_channel::bounded(64);
    let mut audio = AudioState::new(tx, &config);
    let clip = acacia_audio::AudioClip::buffered(std::sync::Arc::from([1.0; 4]), 48_000, 1, 4, 4.0 / 48_000.0);
    let voice = audio.play(&clip, &acacia_audio::AudioPlayOptions::default()).unwrap();
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    world.insert_resource(audio.into_audio());
    enter_world(&mut world, |_| {
        for target_kind in [0, 1] {
            let blank = FfiAudioEffectHandle {
                generation: 0,
                target_id: 0,
                slot: 0,
                target_kind,
            };
            let (status, handle) = kept(blank, |out| {
                let kind = AudioEffectKind::MultibandDynamics as u8;
                if target_kind == 0 {
                    acacia_audio_bus_add_effect(0, kind, out)
                } else {
                    acacia_audio_voice_add_effect(voice.raw(), kind, out)
                }
            });
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(sidechain(handle), (0, 123));
            assert_eq!(acacia_audio_effect_set_sidechain(handle, 1, 0), StatusCode::Ok);
            assert_eq!(sidechain(handle), (1, 0));
            assert_eq!(
                acacia_audio_effect_set_sidechain(handle, 2, 0),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_effect_set_sidechain(handle, 1, u32::MAX),
                StatusCode::InvalidArgument
            );
            assert_eq!(acacia_audio_effect_get_sidechain(handle, Out::null()), -1);
            assert_eq!(sidechain(handle), (1, 0));
            assert_eq!(acacia_audio_effect_set_sidechain(handle, 0, 0), StatusCode::Ok);
            assert_eq!(sidechain(handle), (0, 123));
            assert_eq!(acacia_audio_effect_remove(handle), StatusCode::Ok);
            assert_eq!(sidechain(handle), (-1, 123));
            assert_eq!(
                acacia_audio_effect_set_sidechain(handle, 1, 0),
                StatusCode::InvalidArgument
            );
        }
    })
    .expect("no world is bound");
    let routes: Vec<_> = rx
        .try_iter()
        .filter_map(|command| match command {
            AudioCommand::SetEffectSidechain { target, key, .. } => Some((target, key)),
            _ => None,
        })
        .collect();
    assert_eq!(
        routes,
        vec![
            (
                acacia_audio::AudioEffectTargetKind::Bus(AudioBusId::MASTER),
                Some(AudioBusId::MASTER)
            ),
            (acacia_audio::AudioEffectTargetKind::Bus(AudioBusId::MASTER), None),
            (
                acacia_audio::AudioEffectTargetKind::Voice(voice),
                Some(AudioBusId::MASTER)
            ),
            (acacia_audio::AudioEffectTargetKind::Voice(voice), None),
        ]
    );
}

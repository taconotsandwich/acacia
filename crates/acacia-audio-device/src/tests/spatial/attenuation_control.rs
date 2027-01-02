#[cfg(feature = "dimension-3d")]
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[cfg(feature = "dimension-3d")]
use std::sync::Arc;
fn model() -> acacia_audio_spatial::AudioAttenuationMode {
    acacia_audio_spatial::AudioAttenuationMode::Custom {
        curve: vec![(0.0, 1.0).into(), (10.0, 0.25).into(), (20.0, 0.0).into()],
    }
}

#[test]
fn refused_spatial_command_keeps_its_curve_until_the_caller_releases_it() {
    let (sender, _receiver) = crossbeam_channel::bounded(0);
    let audio = crate::AudioState::new(sender, &acacia_audio_mixer::config::AudioMixerSettings::default());
    let memory = audio.memory();
    let before = memory.usage(None).reserved_bytes;
    let spatial = acacia_audio_spatial::SpatialParams {
        attenuation_model: model(),
        ..Default::default()
    }
    .prepare(&memory)
    .unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > before);
    let rejected = audio
        .try_send(acacia_audio_mixer::command::AudioCommand::SetVoiceSpatial {
            voice_id: acacia_audio_core::AudioVoiceId::from_raw(7),
            spatial,
        })
        .unwrap_err();
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(rejected);
    assert_eq!(memory.usage(None).reserved_bytes, before);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn playback_controller_and_queued_voice_share_one_prepared_attenuation() {
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut audio = crate::AudioState::new(sender, &acacia_audio_mixer::config::AudioMixerSettings::default());
    let clip = acacia_audio_core::AudioClip::buffered(Arc::from([0.25; 64]), 48_000, 1, 64, 0.0);
    let id = audio
        .play(
            &clip,
            &acacia_audio_mixer::state::options::AudioPlayOptions {
                placement: Some(acacia_audio_mixer::state::options::AudioPlacement::At3D(
                    Vector3::UNIT_Z,
                )),
                attenuation: Some(acacia_audio_spatial::spatial::attenuation::AudioAttenuation {
                    model: model(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .unwrap();
    let acacia_audio_mixer::command::AudioCommand::PlayVoice { start, .. } = receiver.recv().unwrap() else {
        panic!("voice start")
    };
    let controller = audio
        .voice_pool
        .virtual_voices
        .iter()
        .find(|voice| voice.id == id)
        .unwrap();
    let queued = start.spatial.as_ref().unwrap();
    assert!(std::ptr::eq(
        controller.attenuation_model.as_ref(),
        queued.attenuation_model.as_ref()
    ));
    assert_eq!(queued.attenuation_model, model());
}

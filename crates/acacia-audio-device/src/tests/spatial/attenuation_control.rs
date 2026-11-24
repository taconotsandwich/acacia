#[cfg(feature = "dimension-3d")]
use std::sync::Arc;
fn model() -> acacia_audio_spatial::AttenuationModel {
    acacia_audio_spatial::AttenuationModel::Custom {
        curve: vec![(0.0, 1.0), (10.0, 0.25), (20.0, 0.0)],
    }
}

#[test]
fn refused_spatial_command_keeps_its_curve_until_the_caller_releases_it() {
    let (sender, _receiver) = crossbeam_channel::bounded(0);
    let audio = crate::AudioState::new(sender, &acacia_audio_mixer::config::AudioConfig::default());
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
            voice_id: acacia_audio_core::VoiceId(7),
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
    let mut audio =
        crate::AudioState::new(sender, &acacia_audio_mixer::config::AudioConfig::default());
    let clip = acacia_audio_core::AudioClip::buffered(Arc::from([0.25; 64]), 48_000, 1, 64, 0.0);
    let id = audio
        .play(
            &clip,
            &acacia_audio_mixer::state::options::PlayOptions {
                placement: Some(acacia_audio_mixer::state::options::Placement::At3D(
                    glam::Vec3::Z,
                )),
                attenuation: Some(acacia_audio_spatial::spatial::attenuation::Attenuation {
                    model: model(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .unwrap();
    let acacia_audio_mixer::command::AudioCommand::PlayVoice { start, .. } =
        receiver.recv().unwrap()
    else {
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

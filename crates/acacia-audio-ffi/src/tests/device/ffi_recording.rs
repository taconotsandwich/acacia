use super::*;
use crate::conversions::FromFfi;
use acacia_audio_core::{AudioClip, AudioClipData};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig};
use acacia_scripting_core::assets::{loaded_asset, release_asset_handle};
use acacia_scripting_core::ffi::world_ptr::enter_world;

/// A status no call writes, to tell a written one apart.
const UNWRITTEN: FfiAudioRecordingStatus = FfiAudioRecordingStatus {
    frames: 7,
    max_frames: 7,
    dropped_frames: 7,
    discontinuities: 7,
    paused: 7,
    finished: 7,
    limit_reached: 7,
};

fn setup(config: AudioConfig) -> (acacia_ecs::World, crossbeam_channel::Receiver<AudioCommand>) {
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let audio = AudioState::new(sender, &config);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    world.insert_resource(ManagedSubscriptions::default());
    (world, receiver)
}

#[test]
fn recording_finish_publishes_an_owned_clip_and_rejects_stale_ids() {
    let layout = acacia_audio_core::SpeakerLayout::new(vec![
        acacia_audio_core::Speaker::TopBackRight,
        acacia_audio_core::Speaker::SideLeft,
    ])
    .unwrap();
    let (mut world, receiver) = setup(AudioConfig {
        mix_layout: Some(layout.clone()),
        ..Default::default()
    });
    let mut uuid = [0u8; 16];
    let mut handle = 0;
    let mut status = UNWRITTEN;
    enter_world(&mut world, |_| {
        let mut id = 0;
        assert_eq!(
            acacia_audio_mixer_start_recording(0, 8, Out::from(&mut id)),
            StatusCode::Ok
        );
        let AudioCommand::SetBusAnalyzer {
            analyzer: Some(mut tap),
            ..
        } = receiver.try_recv().unwrap()
        else {
            panic!("tap")
        };
        tap.analyze(&[0.25, -0.25], 2, 48_000, 0);
        assert_eq!(acacia_audio_recording_set_paused(id, 1), StatusCode::Ok);
        tap.analyze(&[0.5, -0.5], 2, 48_000, 1);
        assert_eq!(
            acacia_audio_recording_get_status(id, Out::from(&mut status)),
            StatusCode::Ok
        );
        assert_eq!(status.paused, 1);
        assert_eq!(acacia_audio_recording_set_paused(id, 0), StatusCode::Ok);
        tap.analyze(&[0.75, -0.75], 2, 48_000, 2);
        assert_eq!(
            acacia_audio_recording_finish(
                id,
                Out::null(),
                Out::from(&mut handle),
                Out::from(&mut status)
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_recording_finish(
                id,
                Out::from(&mut uuid),
                Out::from(&mut handle),
                Out::from(&mut status)
            ),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_recording_release(id),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_recording_stop(id), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
    assert_eq!((status.frames, status.finished, status.paused), (2, 1, 0));
    let clip = loaded_asset::<AudioClip>(handle).unwrap();
    let mut native_layout = acacia_scripting_core::FfiAudioSpeakerLayout {
        channels: 0,
        speaker_count: 0,
        speakers: [0; 18],
    };
    assert_eq!(
        crate::device::acacia_audio_clip_get_speaker_layout(handle, Out::from(&mut native_layout)),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_audio_core::SpeakerLayout::from_ffi(native_layout).unwrap(),
        layout
    );
    assert_eq!(clip.speaker_layout().unwrap(), layout);
    let AudioClipData::Buffer(samples) = &clip.data else {
        panic!("buffered asset")
    };
    assert_eq!(&**samples, [0.25, -0.25, 0.75, -0.75]);
    assert_ne!(uuid, [0u8; 16]);
    release_asset_handle(handle).unwrap();
}

#[test]
fn recording_invalid_arguments_do_not_install_taps_or_consume_handles() {
    let (mut world, receiver) = setup(AudioConfig::default());
    enter_world(&mut world, |_| {
        let mut id = 42;
        assert_eq!(
            acacia_audio_mixer_start_recording(0, 0, Out::from(&mut id)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_start_recording(0, 8, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_start_recording(99, 8, Out::from(&mut id)),
            StatusCode::InvalidArgument
        );
        assert_eq!(id, 42);
        assert!(receiver.is_empty());
        assert_eq!(
            acacia_audio_mixer_start_recording(0, 8, Out::from(&mut id)),
            StatusCode::Ok
        );
        let mut format = FfiAudioPcmFormat {
            sample_rate: 0,
            channels: 0,
        };
        assert_eq!(
            acacia_audio_recording_get_format(id, Out::from(&mut format)),
            StatusCode::Ok
        );
        assert_eq!((format.sample_rate, format.channels), (48_000, 2));
        assert_eq!(
            acacia_audio_recording_set_paused(id, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_recording_release(id), StatusCode::Ok);
        let old = id;
        assert_eq!(
            acacia_audio_mixer_start_recording(0, 8, Out::from(&mut id)),
            StatusCode::Ok
        );
        assert_ne!(old, id);
        assert_eq!(acacia_audio_recording_release(id), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn recording_requires_its_registry_before_installing_a_tap() {
    let (mut world, receiver) = setup(AudioConfig::default());
    world.remove_resource::<ManagedSubscriptions>();
    let mut id = 42;
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_mixer_start_recording(0, 8, Out::from(&mut id)),
            StatusCode::InternalError
        );
    })
    .expect("no world is bound");
    assert_eq!(id, 42);
    assert!(receiver.is_empty());
    assert_eq!(acacia_audio_recording_stop(0), StatusCode::InternalError);
}

use super::*;
use acacia_audio_core::AudioBusId;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::AudioSourceDomain;
use acacia_audio_device::AudioSourceKey;
use acacia_audio_device::{Audio, AudioState};
#[cfg(feature = "dimension-2d")]
use acacia_audio_mixer::components::AudioSource2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::components::AudioSource3D;
use acacia_audio_mixer::components::AudioSourceSettings;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings};
use acacia_core::AssetId;
use acacia_core::engine::ToScript;
use acacia_loader::Handle;

fn setup(capacity: usize) -> (App, crossbeam_channel::Receiver<AudioCommand>) {
    let mut app = App::new();
    app.world.register_component::<AudioSource2D>("AudioSource2D");
    app.world.register_component::<AudioSource3D>("AudioSource3D");
    let (tx, rx) = crossbeam_channel::bounded(capacity);
    app.add_resource(AudioState::new(tx, &AudioMixerSettings::default()).into_audio());
    install(&mut app);
    (app, rx)
}

fn clip() -> AudioClip {
    AudioClip::buffered(vec![0.25; 480].into(), 48_000, 1, 480, 0.01)
}

fn loaded() -> Handle<AudioClip> {
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, clip()));
    handle
}

#[test]
fn ambisonic_source_starts_with_its_world_pose_before_spatial_updates() {
    for dimension in [2, 3] {
        let (mut app, rx) = setup(8);
        app.world
            .register_component::<acacia_ecs::WorldTransform3D>("WorldTransform3D");
        app.world
            .register_component::<acacia_ecs::WorldTransform2D>("WorldTransform2D");
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(
            &handle,
            AudioClip::buffered(vec![0.25; 128].into(), 48_000, 4, 32, 0.0)
                .with_ambisonic_format(Some(acacia_audio_core::AudioAmbisonicFormat::Ambix))
                .unwrap()
                .into(),
        );
        let entity = app.world.spawn();
        let position = glam::Vec3::new(3.0, 4.0, 0.0);
        let rotation = if dimension == 3 {
            glam::Quat::from_rotation_y(0.5)
        } else {
            glam::Quat::from_rotation_z(0.5)
        };
        let settings = AudioSourceSettings {
            sound: Some(handle),
            play_on_start: true,
            cone: Some(acacia_audio_spatial::spatial::cone::AudioCone::default()),
            ..Default::default()
        };
        if dimension == 3 {
            app.world.add_component(entity, AudioSource3D::from(settings));
            app.world.add_component(
                entity,
                acacia_ecs::Transform3D::identity()
                    .with_local_position(position.to_script())
                    .with_local_rotation(rotation.to_script())
                    .to_world(),
            );
        } else {
            app.world.add_component(entity, AudioSource2D::from(settings));
            app.world.add_component(
                entity,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(position.truncate().to_script())
                    .with_local_rotation(0.5)
                    .to_world(),
            );
        }
        app.run_once();
        let AudioCommand::PlayVoice { start, .. } = rx.recv().unwrap() else {
            panic!("source start")
        };
        assert!(start.ambisonic.unwrap().source_rotation.abs_diff_eq(rotation, 1e-6));
        let spatial = start.spatial.unwrap();
        assert_eq!(spatial.position, position);
        let forward = rotation * if dimension == 3 { glam::Vec3::Z } else { glam::Vec3::Y };
        assert!(spatial.cone.unwrap().forward.to_glam().abs_diff_eq(forward, 1e-6));
    }
}

#[test]
fn delayed_source_starts_once_with_component_settings_and_tracks_its_voice() {
    let (mut app, rx) = setup(8);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        AudioSource3D::from(AudioSourceSettings {
            sound: Some(handle.clone()),
            listeners: acacia_audio_spatial::spatial::listeners::AudioListenerSelection::default()
                .with_mask(0x80)
                .with_blend(acacia_audio_spatial::spatial::listeners::AudioListenerBlend::Weighted),
            play_on_start: true,
            bus: AudioBusId::from_raw(1),
            volume: 0.3,
            playback_rate: 1.5,
            time_stretch: acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions::default()
                .with_tempo(0.75)
                .with_transpose_semitones(7.0)
                .with_quality(acacia_audio_voice::voice::time_stretch::AudioTimeStretchQuality::LowLatency),
            pan: -0.25,
            looping: true,
            min_distance: 3.0,
            max_distance: 42.0,
            ..Default::default()
        }),
    );
    app.run_once();
    app.run_once();
    assert!(rx.is_empty());
    acacia_loader::engine::handle_set_loaded(&handle, clip());
    app.run_once();
    let AudioCommand::PlayVoice { voice_id, start, .. } = rx.try_recv().unwrap() else {
        panic!("play command")
    };
    assert_eq!((start.volume, start.playback_rate, start.pan), (0.3, 1.5, -0.25));
    assert_eq!(start.bus, AudioBusId::from_raw(1));
    assert!(start.looping);
    assert_eq!(
        start.listeners,
        acacia_audio_spatial::spatial::listeners::AudioListenerSelection::default()
            .with_mask(0x80)
            .with_blend(acacia_audio_spatial::spatial::listeners::AudioListenerBlend::Weighted)
    );
    assert_eq!(
        start.time_stretch.as_ref().unwrap().options,
        acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions::default()
            .with_tempo(0.75)
            .with_transpose_semitones(7.0)
            .with_quality(acacia_audio_voice::voice::time_stretch::AudioTimeStretchQuality::LowLatency)
    );
    let spatial = start.spatial.unwrap();
    assert_eq!((spatial.min_distance, spatial.max_distance), (3.0, 42.0));
    assert_eq!(
        app.world
            .get_component::<AudioSource3D>(entity)
            .unwrap()
            .settings()
            .instances,
        [voice_id]
    );
    let key = AudioSourceKey {
        entity,
        domain: AudioSourceDomain::Source3D,
    };
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>()).tracked_audio_sources[&key],
        [voice_id]
    );
    app.run_once();
    app.run_once();
    assert!(rx.is_empty(), "completed starts must not replay every frame");
}

#[test]
fn full_queue_retries_2d_start_without_duplicate_instances() {
    let (mut app, rx) = setup(1);
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        AudioSource2D::from(AudioSourceSettings {
            sound: Some(loaded()),
            play_on_start: true,
            bus: AudioBusId::MASTER,
            ..Default::default()
        }),
    );
    AudioState::of(&app.world.resource::<Audio>())
        .try_send(AudioCommand::SetMasterVolume { volume: 0.8 })
        .unwrap();
    app.run_once();
    assert!(
        app.world
            .get_component::<AudioSource2D>(entity)
            .unwrap()
            .settings()
            .instances
            .is_empty()
    );
    rx.try_recv().unwrap();
    app.run_once();
    assert!(matches!(rx.try_recv().unwrap(), AudioCommand::PlayVoice { .. }));
    app.run_once();
    assert!(rx.is_empty());
    assert_eq!(
        app.world
            .get_component::<AudioSource2D>(entity)
            .unwrap()
            .settings()
            .instances
            .len(),
        1
    );
}

#[test]
fn replacing_a_source_component_on_the_same_entity_starts_the_new_source() {
    let (mut app, rx) = setup(8);
    let entity = app.world.spawn();
    let settings = AudioSourceSettings {
        sound: Some(loaded()),
        play_on_start: true,
        ..Default::default()
    };
    app.world.add_component(entity, AudioSource3D::from(settings.clone()));
    app.run_once();
    let AudioCommand::PlayVoice { voice_id: first, .. } = rx.try_recv().unwrap() else {
        panic!("initial play command")
    };
    app.world.remove_component::<AudioSource3D>(entity);
    app.world.add_component(entity, AudioSource3D::from(settings));
    app.run_once();
    assert!(matches!(rx.try_recv().unwrap(), AudioCommand::StopVoice { voice_id, .. } if voice_id == first));
    assert!(matches!(rx.try_recv().unwrap(), AudioCommand::PlayVoice { .. }));
    app.run_once();
    assert!(rx.is_empty());
}

#[test]
fn an_inactive_source_starts_on_enable_and_restarts_on_every_enable() {
    let (mut app, rx) = setup(8);
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        AudioSource2D::from(AudioSourceSettings {
            sound: Some(loaded()),
            play_on_start: true,
            ..Default::default()
        }),
    );
    app.world.set_active(entity, false);
    app.run_once();
    assert!(rx.is_empty());

    app.world.set_active(entity, true);
    app.run_once();
    assert!(matches!(rx.try_recv().unwrap(), AudioCommand::PlayVoice { .. }));
    app.run_once();
    assert!(rx.is_empty());

    let first = app
        .world
        .get_component::<AudioSource2D>(entity)
        .unwrap()
        .settings()
        .instances[0];
    app.world.set_active(entity, false);
    app.world.set_active(entity, true);
    app.run_once();
    assert!(matches!(rx.try_recv().unwrap(), AudioCommand::StopVoice { voice_id, .. } if voice_id == first));
    let AudioCommand::PlayVoice { voice_id: second, .. } = rx.try_recv().unwrap() else {
        panic!("restarted play command")
    };
    assert_eq!(
        app.world
            .get_component::<AudioSource2D>(entity)
            .unwrap()
            .settings()
            .instances,
        [second]
    );
    let key = AudioSourceKey {
        entity,
        domain: AudioSourceDomain::Source2D,
    };
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>()).tracked_audio_sources[&key],
        [second]
    );
    assert!(rx.is_empty());
}

#[test]
fn source_restart_retries_stop_before_play_when_the_queue_is_full() {
    let (mut app, rx) = setup(1);
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        AudioSource2D::from(AudioSourceSettings {
            sound: Some(loaded()),
            play_on_start: true,
            ..Default::default()
        }),
    );
    app.run_once();
    let AudioCommand::PlayVoice { voice_id: first, .. } = rx.try_recv().unwrap() else {
        panic!("initial play command")
    };
    AudioState::of(&app.world.resource::<Audio>())
        .try_send(AudioCommand::SetMasterVolume { volume: 0.8 })
        .unwrap();
    app.world.set_active(entity, false);
    app.world.set_active(entity, true);
    app.run_once();
    assert_eq!(
        app.world
            .get_component::<AudioSource2D>(entity)
            .unwrap()
            .settings()
            .instances,
        [first]
    );
    assert!(matches!(rx.try_recv().unwrap(), AudioCommand::SetMasterVolume { .. }));
    app.run_once();
    assert!(matches!(rx.try_recv().unwrap(), AudioCommand::StopVoice { voice_id, .. } if voice_id == first));
    assert!(
        app.world
            .get_component::<AudioSource2D>(entity)
            .unwrap()
            .settings()
            .instances
            .is_empty()
    );
    app.run_once();
    let AudioCommand::PlayVoice { voice_id: second, .. } = rx.try_recv().unwrap() else {
        panic!("restarted play command")
    };
    assert_eq!(
        app.world
            .get_component::<AudioSource2D>(entity)
            .unwrap()
            .settings()
            .instances,
        [second]
    );
    app.run_once();
    assert!(rx.is_empty());
}

#[test]
#[cfg(feature = "wav")]
fn authored_id_only_handle_resolves_through_the_asset_server() {
    let (mut app, rx) = setup(8);
    let mut bytes = std::io::Cursor::new(Vec::new());
    {
        let mut writer = hound::WavWriter::new(
            &mut bytes,
            hound::WavSpec {
                channels: 1,
                sample_rate: 48_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for _ in 0..480 {
            writer.write_sample(8192i16).unwrap();
        }
        writer.finalize().unwrap();
    }
    let id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(acacia_audio_codec::stream::wav::WavLoader);
    let registered = server.load_from_bytes::<AudioClip>(id, bytes.get_ref());
    assert_eq!(registered.state(), AssetState::Loaded);
    app.add_resource(server);
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        AudioSource2D::from(AudioSourceSettings {
            sound_id: Some(id),
            sound: Some(Handle::new(id)),
            play_on_start: true,
            ..Default::default()
        }),
    );
    app.run_once();
    assert!(matches!(rx.try_recv().unwrap(), AudioCommand::PlayVoice { .. }));
    assert!(
        app.world
            .get_component::<AudioSource2D>(entity)
            .unwrap()
            .settings()
            .sound
            .as_ref()
            .unwrap()
            .get()
            .is_some()
    );
}

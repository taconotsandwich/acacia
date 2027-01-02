use super::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::components::{AudioSource3D, AudioSourceSettings};
use acacia_core::Vector3;
use acacia_core::engine::ToGlam;

#[test]
fn spatial_update_sends_component_runtime_properties() {
    let mut app = App::new();
    app.world.register_component::<AudioSource3D>("AudioSource3D");
    app.world
        .register_component::<acacia_ecs::WorldTransform3D>("WorldTransform3D");
    let (state, rx) = test_audio_state();
    app.add_resource(state.into_audio());
    app.add_resource(AudioSourceVelocityCache::default());
    app.add_system(Phase::LateUpdate, audio_source_spatial_update);
    let entity = app.world.spawn();
    acacia_audio_device::state::track_source(
        AudioState::of_mut(&mut app.world.resource_mut::<Audio>()),
        source3d_key(entity),
        vec![AudioVoiceId::from_raw(17)],
    );
    app.world.add_component(
        entity,
        AudioSource3D::from(AudioSourceSettings {
            instances: vec![AudioVoiceId::from_raw(17)],
            volume: 0.45,
            playback_rate: 1.35,
            pan: -0.25,
            min_distance: 4.0,
            max_distance: 64.0,
            attenuation_model: acacia_audio_spatial::spatial::attenuation::AudioAttenuationMode::Logarithmic,
            ..Default::default()
        }),
    );
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(5.0, 6.0, 7.0))
            .to_world(),
    );

    app.update();

    let command = rx.try_recv().expect("first update is dirty");
    let AudioCommand::UpdateVoice {
        voice_id,
        volume,
        playback_rate,
        pan,
        spatial: Some(spatial),
        ..
    } = command
    else {
        panic!("expected one coalesced UpdateVoice command");
    };
    assert_eq!(voice_id, AudioVoiceId::from_raw(17));
    assert_eq!(volume, 0.45);
    assert_eq!(playback_rate, 1.35);
    assert_eq!(pan, -0.25);
    assert_eq!(spatial.position, glam::Vec3::new(5.0, 6.0, 7.0));
    assert_eq!(spatial.min_distance, 4.0);
    assert_eq!(spatial.max_distance, 64.0);
    assert!(matches!(
        *spatial.attenuation_model,
        acacia_audio_spatial::spatial::attenuation::AudioAttenuationMode::Logarithmic
    ));
    assert!(rx.try_recv().is_err(), "first update must emit one command");

    app.update();
    assert!(rx.try_recv().is_err(), "an unchanged source must not emit an update");

    let mut wt = app
        .world
        .get_component_mut::<acacia_ecs::WorldTransform3D>(entity)
        .expect("source transform");
    *wt = acacia_ecs::engine::world_transform_3d(
        glam::Vec3::new(6.0, 6.0, 7.0),
        wt.rotation().to_glam(),
        wt.scale().to_glam(),
    );
    app.update();

    let command = rx.try_recv().expect("changed transform is dirty");
    let AudioCommand::UpdateVoice {
        voice_id,
        spatial: Some(spatial),
        ..
    } = command
    else {
        panic!("expected one coalesced UpdateVoice command");
    };
    assert_eq!(voice_id, AudioVoiceId::from_raw(17));
    assert_eq!(spatial.position, glam::Vec3::new(6.0, 6.0, 7.0));
    assert!(rx.try_recv().is_err(), "changed source must emit one command");
}

#[test]
fn component_cleanup_frees_voices() {
    let (mut app, rx) = setup_app();
    let entity = app.world.spawn();

    let v1 = AudioVoiceId::from_raw(10);
    let v2 = AudioVoiceId::from_raw(11);
    {
        let mut audio = app.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        acacia_audio_device::state::track_source(state, source3d_key(entity), vec![v1, v2]);

        let voice = acacia_audio_voice::voice::scoring::VirtualVoice {
            id: AudioVoiceId::from_raw(0),
            position: glam::Vec3::ZERO,
            velocity: glam::Vec3::ZERO,
            volume: 1.0,
            playback_rate: 1.0,
            pan: 0.0,
            priority: 128,
            protected: false,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: linear_attenuation(),
            state: acacia_audio_voice::voice::source::AudioPlaybackState::Playing,
            bus: acacia_audio_core::AudioBusId::from_raw(1),
            playback_position: 0,
        };
        state.voice_pool.prepare_restore(2).unwrap();
        let mut v = voice.clone();
        v.id = v1;
        state.voice_pool.virtual_voices.push_reserved(v);
        let mut v = voice;
        v.id = v2;
        state.voice_pool.virtual_voices.push_reserved(v);
    }

    // Despawn the entity to make it dead.
    app.world.despawn(entity);

    app.update();

    // Should have sent 2 StopVoice commands.
    let mut stop_count = 0;
    let mut stopped_ids = Vec::new();
    while let Ok(cmd) = rx.try_recv() {
        if let AudioCommand::StopVoice { voice_id, fade } = cmd {
            stop_count += 1;
            stopped_ids.push(voice_id);
            assert_eq!(fade, AudioFade::IMMEDIATE);
        }
    }
    assert_eq!(stop_count, 2);
    assert!(stopped_ids.contains(&v1));
    assert!(stopped_ids.contains(&v2));

    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    assert!(!state.tracked_audio_sources.contains_key(&source3d_key(entity)));
    assert_eq!(state.voice_pool.virtual_voices.len(), 0);
}

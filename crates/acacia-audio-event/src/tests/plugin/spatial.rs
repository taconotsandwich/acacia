use super::*;
use acacia_audio_device::AudioSourceDomain;
use acacia_audio_device::AudioState;
use acacia_audio_device::state::AudioSourceVelocityCache;
use acacia_audio_mixer::config::AudioConfig;

#[test]
fn source_listener_changes_retry_without_advancing_the_accepted_selection() {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(tx, &AudioConfig::default());
    let clip = acacia_audio_core::AudioClip::buffered(vec![0.25; 480].into(), 48_000, 1, 480, 0.01);
    let voice = state.play(&clip, &Default::default()).unwrap();
    let mut settings = AudioSourceSettings {
        instances: vec![voice],
        listeners: acacia_audio_spatial::spatial::listeners::ListenerSelection {
            mask: 0x80,
            blend: acacia_audio_spatial::spatial::listeners::ListenerBlend::Weighted,
        },
        ..Default::default()
    };
    acacia_audio_device::state::track_source(
        &mut state,
        source3d_key(Entity::new(1, 0)),
        vec![voice],
    );
    let mut cache = AudioSourceVelocityCache::default();
    let mut update = |state: &mut AudioState, settings: &AudioSourceSettings| {
        update_source_spatial(
            state,
            &mut cache,
            Entity::new(1, 0),
            AudioSourceDomain::Source3D,
            settings,
            (glam::Vec3::ZERO, glam::Quat::IDENTITY),
            0.1,
        );
    };
    update(&mut state, &settings);
    assert_eq!(
        state.voice_listeners(voice).unwrap(),
        acacia_audio_spatial::spatial::listeners::ListenerSelection::default()
    );
    assert!(matches!(rx.recv().unwrap(), AudioCommand::PlayVoice { .. }));
    update(&mut state, &settings);
    assert_eq!(state.voice_listeners(voice).unwrap(), settings.listeners);
    assert!(
        matches!(rx.recv().unwrap(), AudioCommand::UpdateVoice { listeners, .. } if listeners == settings.listeners)
    );
    update(&mut state, &settings);
    assert!(rx.is_empty());
    settings.listeners.mask = 0;
    update(&mut state, &settings);
    assert_eq!(state.voice_listeners(voice).unwrap().mask, 0);
    assert!(
        matches!(rx.recv().unwrap(), AudioCommand::UpdateVoice { listeners, .. } if listeners.mask == 0)
    );
}

fn drain_spatial_velocity(rx: &crossbeam_channel::Receiver<AudioCommand>) -> Option<glam::Vec3> {
    let mut velocity = None;
    while let Ok(cmd) = rx.try_recv() {
        if let AudioCommand::UpdateVoice {
            spatial: Some(spatial),
            ..
        } = cmd
        {
            velocity = Some(spatial.velocity);
        }
    }
    velocity
}

#[test]
fn source_velocity_zero_on_first_frame_then_nonzero_when_moving() {
    let (mut state, rx) = test_audio_state();
    let mut cache = AudioSourceVelocityCache::default();
    let entity = Entity::new(1, 0);
    acacia_audio_device::state::track_source(&mut state, source3d_key(entity), vec![VoiceId(1)]);
    let settings = AudioSourceSettings {
        instances: vec![VoiceId(1)],
        ..Default::default()
    };

    // First observation -> velocity zero.
    update_source_spatial(
        &mut state,
        &mut cache,
        entity,
        AudioSourceDomain::Source3D,
        &settings,
        (glam::Vec3::ZERO, glam::Quat::IDENTITY),
        0.1,
    );
    assert_eq!(drain_spatial_velocity(&rx), Some(glam::Vec3::ZERO));

    // Moved 1 unit on x over 0.1s -> velocity (10, 0, 0).
    update_source_spatial(
        &mut state,
        &mut cache,
        entity,
        AudioSourceDomain::Source3D,
        &settings,
        (glam::Vec3::new(1.0, 0.0, 0.0), glam::Quat::IDENTITY),
        0.1,
    );
    assert_eq!(
        drain_spatial_velocity(&rx),
        Some(glam::Vec3::new(10.0, 0.0, 0.0))
    );
}

#[test]
fn source_velocity_zero_on_teleport() {
    let (mut state, rx) = test_audio_state();
    let mut cache = AudioSourceVelocityCache::default();
    let entity = Entity::new(2, 0);
    acacia_audio_device::state::track_source(&mut state, source3d_key(entity), vec![VoiceId(1)]);
    let settings = AudioSourceSettings {
        instances: vec![VoiceId(1)],
        ..Default::default()
    };

    update_source_spatial(
        &mut state,
        &mut cache,
        entity,
        AudioSourceDomain::Source3D,
        &settings,
        (glam::Vec3::ZERO, glam::Quat::IDENTITY),
        0.1,
    );
    let _ = drain_spatial_velocity(&rx);

    // Jump 200 units in one frame -> treated as teleport -> velocity zero.
    update_source_spatial(
        &mut state,
        &mut cache,
        entity,
        AudioSourceDomain::Source3D,
        &settings,
        (glam::Vec3::new(200.0, 0.0, 0.0), glam::Quat::IDENTITY),
        0.1,
    );
    assert_eq!(drain_spatial_velocity(&rx), Some(glam::Vec3::ZERO));
}

#[test]
fn changing_source_orientation_updates_directional_cone_without_motion() {
    let (mut state, rx) = test_audio_state();
    let mut cache = AudioSourceVelocityCache::default();
    let settings = AudioSourceSettings {
        instances: vec![VoiceId(1)],
        cone: Some(acacia_audio_spatial::spatial::cone::DirectionalCone::default()),
        ..Default::default()
    };
    acacia_audio_device::state::track_source(
        &mut state,
        source3d_key(Entity::new(1, 0)),
        vec![VoiceId(1)],
    );
    for forward in [glam::Vec3::Z, glam::Vec3::X] {
        update_source_spatial(
            &mut state,
            &mut cache,
            Entity::new(1, 0),
            AudioSourceDomain::Source3D,
            &settings,
            (
                glam::Vec3::ZERO,
                glam::Quat::from_rotation_arc(glam::Vec3::Z, forward),
            ),
            0.1,
        );
        let AudioCommand::UpdateVoice {
            spatial: Some(spatial),
            ..
        } = rx.try_recv().unwrap()
        else {
            panic!("expected source update");
        };
        assert!(spatial.cone.unwrap().forward.abs_diff_eq(forward, 1e-6));
    }
}

#[test]
fn cleanup_prunes_velocity_cache_for_dead_entities() {
    let (mut app, _rx) = setup_app();
    let alive = app.world.spawn();
    app.world.add_component(alive, AudioSource3D::default());
    let dead = app.world.spawn();
    app.world.add_component(dead, AudioSource3D::default());

    {
        let cache = app.world.resource_mut::<AudioSourceVelocityCache>();
        cache.positions.insert(alive, glam::Vec3::ZERO);
        cache.positions.insert(dead, glam::Vec3::ZERO);
    }

    app.world.despawn(dead);
    app.update();

    let cache = app.world.resource::<AudioSourceVelocityCache>();
    assert!(cache.positions.contains_key(&alive));
    assert!(!cache.positions.contains_key(&dead));
}

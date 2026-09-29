use super::*;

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
    let (state, rx) = test_audio_state();
    let mut cache = AudioSourceVelocityCache::default();
    let entity = Entity::new(1, 0);
    let settings = AudioSourceSettings {
        instances: vec![VoiceId(1)],
        ..Default::default()
    };

    // First observation -> velocity zero.
    update_source_spatial(
        &state,
        &mut cache,
        entity,
        AudioSourceDomain::Source3D,
        &settings,
        (glam::Vec3::ZERO, glam::Vec3::Z),
        0.1,
    );
    assert_eq!(drain_spatial_velocity(&rx), Some(glam::Vec3::ZERO));

    // Moved 1 unit on x over 0.1s -> velocity (10, 0, 0).
    update_source_spatial(
        &state,
        &mut cache,
        entity,
        AudioSourceDomain::Source3D,
        &settings,
        (glam::Vec3::new(1.0, 0.0, 0.0), glam::Vec3::Z),
        0.1,
    );
    assert_eq!(
        drain_spatial_velocity(&rx),
        Some(glam::Vec3::new(10.0, 0.0, 0.0))
    );
}

#[test]
fn source_velocity_zero_on_teleport() {
    let (state, rx) = test_audio_state();
    let mut cache = AudioSourceVelocityCache::default();
    let entity = Entity::new(2, 0);
    let settings = AudioSourceSettings {
        instances: vec![VoiceId(1)],
        ..Default::default()
    };

    update_source_spatial(
        &state,
        &mut cache,
        entity,
        AudioSourceDomain::Source3D,
        &settings,
        (glam::Vec3::ZERO, glam::Vec3::Z),
        0.1,
    );
    let _ = drain_spatial_velocity(&rx);

    // Jump 200 units in one frame -> treated as teleport -> velocity zero.
    update_source_spatial(
        &state,
        &mut cache,
        entity,
        AudioSourceDomain::Source3D,
        &settings,
        (glam::Vec3::new(200.0, 0.0, 0.0), glam::Vec3::Z),
        0.1,
    );
    assert_eq!(drain_spatial_velocity(&rx), Some(glam::Vec3::ZERO));
}

#[test]
fn changing_source_orientation_updates_directional_cone_without_motion() {
    let (state, rx) = test_audio_state();
    let mut cache = AudioSourceVelocityCache::default();
    let settings = AudioSourceSettings {
        instances: vec![VoiceId(1)],
        cone: Some(crate::DirectionalCone::default()),
        ..Default::default()
    };
    for forward in [glam::Vec3::Z, glam::Vec3::X] {
        update_source_spatial(
            &state,
            &mut cache,
            Entity::new(1, 0),
            AudioSourceDomain::Source3D,
            &settings,
            (glam::Vec3::ZERO, forward),
            0.1,
        );
        let AudioCommand::UpdateVoice {
            spatial: Some(spatial),
            ..
        } = rx.try_recv().unwrap()
        else {
            panic!("expected source update");
        };
        assert_eq!(spatial.cone.unwrap().forward, forward);
    }
}

#[test]
fn listener_velocity_from_successive_syncs() {
    let (state, rx) = test_audio_state();
    let mut listener_state = ListenerState::default();
    let mut cache = AudioSourceVelocityCache::default();

    // First sync establishes the previous position -> velocity zero.
    send_listener_state(
        &mut listener_state,
        &mut cache,
        &state,
        glam::Vec3::ZERO,
        glam::Vec3::NEG_Z,
        glam::Vec3::Y,
        0.5,
    );
    assert_eq!(listener_state.velocity, glam::Vec3::ZERO);

    // Second sync after moving 2 units over 0.5s -> velocity (4, 0, 0).
    send_listener_state(
        &mut listener_state,
        &mut cache,
        &state,
        glam::Vec3::new(2.0, 0.0, 0.0),
        glam::Vec3::NEG_Z,
        glam::Vec3::Y,
        0.5,
    );
    assert_eq!(listener_state.velocity, glam::Vec3::new(4.0, 0.0, 0.0));

    let mut last_velocity = None;
    while let Ok(cmd) = rx.try_recv() {
        if let AudioCommand::SetListener {
            listener: Some(listener),
            ..
        } = cmd
        {
            last_velocity = Some(listener.state.velocity);
        }
    }
    assert_eq!(last_velocity, Some(glam::Vec3::new(4.0, 0.0, 0.0)));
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

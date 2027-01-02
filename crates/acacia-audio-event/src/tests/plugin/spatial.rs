use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::AudioSourceDomain;
use acacia_audio_device::state::AudioSourceVelocityCache;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Vector2, Vector3};

#[test]
fn source_listener_changes_retry_without_advancing_the_accepted_selection() {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(tx, &AudioMixerSettings::default());
    let clip = acacia_audio_core::AudioClip::buffered(vec![0.25; 480].into(), 48_000, 1, 480, 0.01);
    let voice = state
        .play(&clip, &acacia_audio_mixer::state::options::AudioPlayOptions::default())
        .unwrap();
    let mut settings = AudioSourceSettings {
        instances: vec![voice],
        listeners: acacia_audio_spatial::spatial::listeners::AudioListenerSelection {
            mask: 0x80,
            blend: acacia_audio_spatial::spatial::listeners::AudioListenerBlend::Weighted,
        },
        ..Default::default()
    };
    acacia_audio_device::state::track_source(&mut state, source3d_key(Entity::new(1, 0)), vec![voice]);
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
        acacia_audio_spatial::spatial::listeners::AudioListenerSelection::default()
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
    assert!(matches!(rx.recv().unwrap(), AudioCommand::UpdateVoice { listeners, .. } if listeners.mask == 0));
}

fn drain_spatial_velocity(rx: &crossbeam_channel::Receiver<AudioCommand>) -> Option<glam::Vec3> {
    let mut velocity = None;
    while let Ok(cmd) = rx.try_recv() {
        if let AudioCommand::UpdateVoice {
            spatial: Some(spatial), ..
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
    acacia_audio_device::state::track_source(&mut state, source3d_key(entity), vec![AudioVoiceId::from_raw(1)]);
    let settings = AudioSourceSettings {
        instances: vec![AudioVoiceId::from_raw(1)],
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
    assert_eq!(drain_spatial_velocity(&rx), Some(glam::Vec3::new(10.0, 0.0, 0.0)));
}

#[test]
fn source_velocity_zero_on_teleport() {
    let (mut state, rx) = test_audio_state();
    let mut cache = AudioSourceVelocityCache::default();
    let entity = Entity::new(2, 0);
    acacia_audio_device::state::track_source(&mut state, source3d_key(entity), vec![AudioVoiceId::from_raw(1)]);
    let settings = AudioSourceSettings {
        instances: vec![AudioVoiceId::from_raw(1)],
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
        instances: vec![AudioVoiceId::from_raw(1)],
        cone: Some(acacia_audio_spatial::spatial::cone::AudioCone::default()),
        ..Default::default()
    };
    acacia_audio_device::state::track_source(
        &mut state,
        source3d_key(Entity::new(1, 0)),
        vec![AudioVoiceId::from_raw(1)],
    );
    for forward in [glam::Vec3::Z, glam::Vec3::X] {
        update_source_spatial(
            &mut state,
            &mut cache,
            Entity::new(1, 0),
            AudioSourceDomain::Source3D,
            &settings,
            (glam::Vec3::ZERO, glam::Quat::from_rotation_arc(glam::Vec3::Z, forward)),
            0.1,
        );
        let AudioCommand::UpdateVoice {
            spatial: Some(spatial), ..
        } = rx.try_recv().unwrap()
        else {
            panic!("expected source update");
        };
        assert!(spatial.cone.unwrap().forward.to_glam().abs_diff_eq(forward, 1e-6));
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
        let mut cache = app.world.resource_mut::<AudioSourceVelocityCache>();
        cache.positions.insert(alive, glam::Vec3::ZERO);
        cache.positions.insert(dead, glam::Vec3::ZERO);
    }

    app.world.despawn(dead);
    app.update();

    let cache = app.world.resource::<AudioSourceVelocityCache>();
    assert!(cache.positions.contains_key(&alive));
    assert!(!cache.positions.contains_key(&dead));
}

#[test]
fn attached_3d_voice_follows_transform_only_entity_across_frames() {
    use acacia_audio_device::state::internal::AudioStateInternal as _;
    use acacia_audio_mixer::state::options::{AudioPlacement, AudioPlayOptions};

    let mut app = App::new();
    app.world.register_component::<AudioSource3D>("AudioSource3D");
    app.world
        .register_component::<acacia_ecs::WorldTransform3D>("WorldTransform3D");
    let (state, rx) = test_audio_state();
    app.add_resource(state.into_audio());
    app.add_resource(AudioSourceVelocityCache::default());
    app.add_resource(AudioCleanupScratch::default());
    app.add_system(Phase::LateUpdate, audio_source_spatial_update);
    app.add_system(Phase::LateUpdate, audio_source_cleanup);

    let entity = app.world.spawn();
    let initial_pos = glam::Vec3::new(1.0, 2.0, 3.0);
    let initial_rot = glam::Quat::from_rotation_y(0.5);
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(initial_pos.to_script())
            .with_local_rotation(initial_rot.to_script())
            .to_world(),
    );

    let clip = acacia_audio_core::AudioClip::buffered(vec![0.25; 480].into(), 48_000, 1, 480, 0.01);
    let voice = AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(
            &clip,
            &AudioPlayOptions {
                placement: Some(AudioPlacement::Attached3D(entity)),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(matches!(rx.try_recv().unwrap(), AudioCommand::PlayVoice { .. }));

    // Frame 1: observes pose, sends SetVoicePosition, and cleanup retains both voice and pose.
    app.update();
    let AudioCommand::SetVoicePosition {
        voice_id,
        position,
        source_rotation,
    } = rx.try_recv().expect("first frame updates attached voice pose")
    else {
        panic!("expected SetVoicePosition");
    };
    assert_eq!(voice_id, voice);
    assert_eq!(position, initial_pos);
    assert!(source_rotation.unwrap().abs_diff_eq(initial_rot.normalize(), 1e-6));
    assert!(rx.try_recv().is_err(), "cleanup must not stop attached voice");
    let key = source3d_key(entity);
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .source_pose_internal(key)
            .is_some()
    );
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .tracked_audio_sources
            .contains_key(&key)
    );

    // Frame 2: unchanged transform emits no redundant command and retains pose.
    app.update();
    assert!(rx.try_recv().is_err());
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .source_pose_internal(key)
            .is_some()
    );

    // Frame 3: moved transform emits updated position and rotation.
    let moved_pos = glam::Vec3::new(4.0, 5.0, 6.0);
    let moved_rot = glam::Quat::from_rotation_y(1.25);
    let mut transform = app
        .world
        .get_component_mut::<acacia_ecs::WorldTransform3D>(entity)
        .unwrap();
    *transform = acacia_ecs::engine::world_transform_3d(moved_pos, moved_rot, transform.scale().to_glam());
    app.update();
    let AudioCommand::SetVoicePosition {
        voice_id,
        position,
        source_rotation,
    } = rx.try_recv().expect("moved entity updates attached voice pose")
    else {
        panic!("expected SetVoicePosition");
    };
    assert_eq!(voice_id, voice);
    assert_eq!(position, moved_pos);
    assert!(source_rotation.unwrap().abs_diff_eq(moved_rot.normalize(), 1e-6));
    assert!(rx.try_recv().is_err());

    // Frame 4: despawning the entity stops the attached voice and drops its pose.
    app.world.despawn(entity);
    app.update();
    assert!(matches!(
        rx.try_recv().unwrap(),
        AudioCommand::StopVoice { voice_id, .. } if voice_id == voice
    ));
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    assert!(state.source_pose_internal(key).is_none());
    assert!(!state.tracked_audio_sources.contains_key(&key));
}

#[test]
fn attached_2d_voice_follows_transform_only_entity_across_frames() {
    use acacia_audio_device::state::internal::AudioStateInternal as _;
    use acacia_audio_mixer::components::AudioSource2D;
    use acacia_audio_mixer::state::options::{AudioPlacement, AudioPlayOptions};

    let mut app = App::new();
    app.world.register_component::<AudioSource2D>("AudioSource2D");
    app.world
        .register_component::<acacia_ecs::WorldTransform2D>("WorldTransform2D");
    let (state, rx) = test_audio_state();
    app.add_resource(state.into_audio());
    app.add_resource(AudioSourceVelocityCache::default());
    app.add_resource(AudioCleanupScratch::default());
    app.add_system(Phase::LateUpdate, audio_source_spatial_update);
    app.add_system(Phase::LateUpdate, audio_source_cleanup);

    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(2.0, -3.0))
            .with_local_rotation(0.75)
            .to_world(),
    );

    let clip = acacia_audio_core::AudioClip::buffered(vec![0.25; 480].into(), 48_000, 1, 480, 0.01);
    let voice = AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(
            &clip,
            &AudioPlayOptions {
                placement: Some(AudioPlacement::Attached2D(entity)),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(matches!(rx.try_recv().unwrap(), AudioCommand::PlayVoice { .. }));

    app.update();
    let AudioCommand::SetVoicePosition {
        voice_id,
        position,
        source_rotation,
    } = rx.try_recv().expect("first frame updates attached 2D voice")
    else {
        panic!("expected SetVoicePosition");
    };
    assert_eq!(voice_id, voice);
    assert_eq!(position, glam::Vec3::new(2.0, -3.0, 0.0));
    assert!(
        source_rotation
            .unwrap()
            .abs_diff_eq(glam::Quat::from_rotation_z(0.75), 1e-6)
    );
    assert!(rx.try_recv().is_err());

    let mut transform = app
        .world
        .get_component_mut::<acacia_ecs::WorldTransform2D>(entity)
        .unwrap();
    *transform = acacia_ecs::engine::world_transform_2d(glam::Vec2::new(9.0, 4.0), -0.25, transform.scale().to_glam());
    app.update();
    let AudioCommand::SetVoicePosition {
        voice_id,
        position,
        source_rotation,
    } = rx.try_recv().expect("moved 2D entity updates attached voice")
    else {
        panic!("expected SetVoicePosition");
    };
    assert_eq!(voice_id, voice);
    assert_eq!(position, glam::Vec3::new(9.0, 4.0, 0.0));
    assert!(
        source_rotation
            .unwrap()
            .abs_diff_eq(glam::Quat::from_rotation_z(-0.25), 1e-6)
    );

    let key = AudioSourceKey {
        entity,
        domain: AudioSourceDomain::Source2D,
    };
    app.world.remove_component::<acacia_ecs::WorldTransform2D>(entity);
    app.update();
    assert!(matches!(
        rx.try_recv().unwrap(),
        AudioCommand::StopVoice { voice_id, .. } if voice_id == voice
    ));
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    assert!(state.source_pose_internal(key).is_none());
    assert!(!state.tracked_audio_sources.contains_key(&key));
}

#[test]
fn spawn_2d_and_spawn_3d_handle_placement_and_reject_playback_placement() {
    use acacia_audio_mixer::components::AudioSource2D;
    use acacia_audio_mixer::state::options::{AudioPlacement, AudioPlayOptions};

    let (mut app, rx) = setup_app();
    app.world.register_component::<AudioSource2D>("AudioSource2D");
    app.world
        .register_component::<acacia_ecs::WorldTransform2D>("WorldTransform2D");
    app.world.register_component::<acacia_ecs::Transform2D>("Transform2D");
    app.world.register_component::<acacia_ecs::Transform3D>("Transform3D");
    app.add_plugin(acacia_node::NodePlugin);

    let clip = acacia_audio_core::AudioClip::buffered(vec![0.25; 480].into(), 48_000, 1, 480, 0.01);
    let handle = acacia_loader::Handle::<acacia_audio_core::AudioClip>::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, clip));

    // Reject placement inside playback options.
    let bad = AudioSpawnOptions {
        playback: AudioPlayOptions {
            placement: Some(AudioPlacement::At3D(Vector3::UNIT_X)),
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(spawn_3d(&mut app.world, handle.clone(), &bad).is_err());
    assert!(spawn_2d(&mut app.world, handle.clone(), &bad).is_err());

    // Reject dimension mismatch.
    assert!(
        spawn_3d(
            &mut app.world,
            handle.clone(),
            &AudioSpawnOptions {
                placement: Some(AudioPlacement::At2D(Vector2::UNIT_X)),
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        spawn_2d(
            &mut app.world,
            handle.clone(),
            &AudioSpawnOptions {
                placement: Some(AudioPlacement::At3D(Vector3::UNIT_X)),
                ..Default::default()
            }
        )
        .is_err()
    );

    // Spawn 3D at position and verify transform + spatial PlayVoice.
    let e3 = spawn_3d(
        &mut app.world,
        handle.clone(),
        &AudioSpawnOptions {
            placement: Some(AudioPlacement::At3D(Vector3::new(3.0, 4.0, 5.0))),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        app.world
            .get_component::<acacia_ecs::WorldTransform3D>(e3)
            .unwrap()
            .position(),
        Vector3::new(3.0, 4.0, 5.0)
    );
    let AudioCommand::PlayVoice { start, .. } = rx.try_recv().unwrap() else {
        panic!("expected PlayVoice from spawn_3d");
    };
    assert_eq!(start.spatial.unwrap().position, glam::Vec3::new(3.0, 4.0, 5.0));

    // Spawn 2D attached to existing entity.
    let host = app.world.spawn();
    app.world.add_component(
        host,
        acacia_ecs::engine::world_transform_2d(glam::Vec2::new(-2.0, 7.0), 0.0, glam::Vec2::ONE),
    );
    let e2 = spawn_2d(
        &mut app.world,
        handle,
        &AudioSpawnOptions {
            placement: Some(AudioPlacement::Attached2D(host)),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(e2, host);
    assert!(app.world.get_component::<AudioSource2D>(host).is_some());
    let AudioCommand::PlayVoice { start, .. } = rx.try_recv().unwrap() else {
        panic!("expected PlayVoice from spawn_2d");
    };
    assert_eq!(start.spatial.unwrap().position, glam::Vec3::new(-2.0, 7.0, 0.0));
}

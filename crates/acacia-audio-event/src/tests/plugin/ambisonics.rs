use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioAmbisonicFormat, AudioClip};
use acacia_audio_device::AudioSourceDomain;
use acacia_audio_device::state::AudioSourceVelocityCache;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::{state::options::AudioPlacement, state::options::AudioPlayOptions};
use acacia_audio_spatial::{AudioAmbisonicOptions, AudioAmbisonicSpace};
use acacia_core::Vector3;
use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, ToScript};
use glam::{Quat, Vec3};

fn scene() -> (App, Entity, AudioClip) {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        buffer_size: 32,
        ..Default::default()
    });
    app.add_plugin(AudioPlugin::without_output());
    app.world
        .register_component::<acacia_ecs::WorldTransform3D>("WorldTransform3D");
    let entity = app.world.spawn();
    app.world.add_component(entity, AudioSource3D::default());
    app.world.add_component(entity, acacia_ecs::WorldTransform3D::default());
    app.run_once();
    let clip = AudioClip::buffered([1.0, 0.0, 0.0, 1.0].repeat(4096).into(), 48_000, 4, 4096, 0.0)
        .with_ambisonic_format(Some(AudioAmbisonicFormat::Ambix))
        .unwrap()
        .into();
    (app, entity, clip)
}

fn assert_samples(app: &mut App, expected: [f32; 2]) {
    let output = AudioState::of(&app.world.resource::<Audio>()).render(16).unwrap();
    for frame in output.as_chunks::<2>().0 {
        for (value, expected) in frame.iter().zip(expected) {
            assert!((value - expected).abs() < 1e-5, "{frame:?} != {expected}");
        }
    }
}

#[test]
fn ambisonic_2d_source_rotation_updates_without_moving_the_entity() {
    let (mut app, entity, _) = scene();
    app.world
        .register_component::<acacia_ecs::WorldTransform2D>("WorldTransform2D");
    app.world
        .add_component(entity, acacia_audio_mixer::components::AudioSource2D::default());
    app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_rotation(std::f32::consts::PI)
            .to_world(),
    );
    app.run_once();
    let clip = AudioClip::buffered([1.0, 1.0, 0.0, 0.0].repeat(128).into(), 48_000, 4, 128, 0.0)
        .with_ambisonic_format(Some(AudioAmbisonicFormat::Ambix))
        .unwrap();
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(
            &clip,
            &AudioPlayOptions {
                placement: Some(AudioPlacement::Attached2D(entity)),
                ..Default::default()
            },
        )
        .unwrap();
    assert_samples(&mut app, [0.0, 1.0]);
    let mut wt = app
        .world
        .get_component_mut::<acacia_ecs::WorldTransform2D>(entity)
        .unwrap();
    *wt = acacia_ecs::engine::world_transform_2d(wt.position().to_glam(), 0.0, wt.scale().to_glam());
    app.run_once();
    assert_samples(&mut app, [1.0, 0.0]);
}

#[test]
fn attached_ambisonic_offsets_survive_entity_rotation_detach_and_reattach() {
    let (mut app, entity, clip) = scene();
    let left = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let mut wt = app
        .world
        .get_component_mut::<acacia_ecs::WorldTransform3D>(entity)
        .unwrap();
    *wt = acacia_ecs::engine::world_transform_3d(wt.position().to_glam(), left, wt.scale().to_glam());
    app.run_once();
    let voice = AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(
            &clip,
            &AudioPlayOptions {
                placement: Some(AudioPlacement::Attached3D(entity)),
                ..Default::default()
            },
        )
        .unwrap();
    // Keep the original component's bookkeeping entry to exercise detachment.
    app.world
        .get_component_mut::<AudioSource3D>(entity)
        .unwrap()
        .settings_mut()
        .instances
        .push(voice);
    assert_samples(&mut app, [1.0, 0.0]);
    AudioState::of(&app.world.resource::<Audio>())
        .set_ambisonic_rotation(voice, left.inverse())
        .unwrap();
    assert_samples(&mut app, [0.5, 0.5]);
    let mut wt = app
        .world
        .get_component_mut::<acacia_ecs::WorldTransform3D>(entity)
        .unwrap();
    *wt = acacia_ecs::engine::world_transform_3d(wt.position().to_glam(), left * left, wt.scale().to_glam());
    app.run_once();
    assert_samples(&mut app, [1.0, 0.0]);
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .voice_ambisonic_options(voice)
            .unwrap()
            .unwrap()
            .rotation
            .to_glam()
            .abs_diff_eq(left.inverse(), 1e-6)
    );

    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .set_placement(voice, AudioPlacement::At3D(Vector3::ZERO))
        .unwrap();
    app.world
        .get_component_mut::<AudioSource3D>(entity)
        .unwrap()
        .settings_mut()
        .volume = 0.2;
    let mut wt = app
        .world
        .get_component_mut::<acacia_ecs::WorldTransform3D>(entity)
        .unwrap();
    *wt = acacia_ecs::engine::world_transform_3d(wt.position().to_glam(), Quat::IDENTITY, wt.scale().to_glam());
    app.run_once();
    assert_samples(&mut app, [0.0, 1.0]);
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .tracked_audio_sources
            .is_empty()
    );

    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .set_placement(voice, AudioPlacement::Attached3D(entity))
        .unwrap();
    app.run_once();
    assert_samples(&mut app, [0.0, 0.2]);
    app.world.despawn(entity);
    app.run_once();
    AudioState::of(&app.world.resource::<Audio>()).render(240).unwrap();
    assert_samples(&mut app, [0.0, 0.0]);
    assert!(AudioState::of(&app.world.resource::<Audio>()).source_poses.is_empty());
}

#[test]
fn listener_relative_ambisonic_playback_ignores_the_attached_entity_orientation() {
    let (mut app, entity, clip) = scene();
    let left = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let voice = AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(
            &clip,
            &AudioPlayOptions {
                placement: Some(AudioPlacement::Attached3D(entity)),
                ambisonic: Some(AudioAmbisonicOptions {
                    rotation: left.to_script(),
                    space: AudioAmbisonicSpace::Listener,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .unwrap();
    assert_samples(&mut app, [1.0, 0.0]);
    let mut wt = app
        .world
        .get_component_mut::<acacia_ecs::WorldTransform3D>(entity)
        .unwrap();
    *wt = acacia_ecs::engine::world_transform_3d(wt.position().to_glam(), left.inverse(), wt.scale().to_glam());
    app.run_once();
    assert_samples(&mut app, [1.0, 0.0]);
    AudioState::of(&app.world.resource::<Audio>())
        .set_ambisonic_rotation(voice, Quat::IDENTITY)
        .unwrap();
    assert_samples(&mut app, [0.5, 0.5]);
}

#[test]
fn source_rotation_queue_retries_publish_the_latest_observation() {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(tx, &AudioMixerSettings::default());
    let clip = AudioClip::buffered(vec![0.25; 128].into(), 48_000, 4, 32, 0.0);
    let entity = Entity::new(1, 0);
    let voice = state
        .play(
            &clip,
            &AudioPlayOptions {
                placement: Some(AudioPlacement::Attached3D(entity)),
                ambisonic: Some(AudioAmbisonicOptions::default()),
                ..Default::default()
            },
        )
        .unwrap();
    let mut cache = AudioSourceVelocityCache::default();
    let source = AudioSourceSettings::default();
    let rotation = Quat::from_rotation_y(0.5);
    update_source_spatial(
        &mut state,
        &mut cache,
        entity,
        AudioSourceDomain::Source3D,
        &source,
        (Vec3::ZERO, rotation),
        0.1,
    );
    assert!(!cache.voice_updates.contains_key(&voice));
    rx.recv().unwrap();
    let latest = rotation * rotation;
    update_source_spatial(
        &mut state,
        &mut cache,
        entity,
        AudioSourceDomain::Source3D,
        &source,
        (Vec3::ZERO, latest),
        0.1,
    );
    let AudioCommand::UpdateVoice {
        source_rotation: Some(applied),
        ..
    } = rx.recv().unwrap()
    else {
        panic!("source update")
    };
    assert!(applied.abs_diff_eq(latest, 1e-6));
    update_source_spatial(
        &mut state,
        &mut cache,
        entity,
        AudioSourceDomain::Source3D,
        &source,
        (Vec3::ZERO, latest),
        0.1,
    );
    assert!(rx.is_empty());
    update_source_spatial(
        &mut state,
        &mut cache,
        entity,
        AudioSourceDomain::Source3D,
        &source,
        (Vec3::ZERO, Quat::from_array([0.0; 4])),
        0.1,
    );
    assert!(rx.is_empty());
    assert!(
        state.source_poses[&source3d_key(entity)]
            .rotation
            .abs_diff_eq(latest, 1e-6)
    );
}

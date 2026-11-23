use super::*;
use acacia_audio_core::{AmbisonicFormat, AudioClip};
use acacia_audio_device::AudioSourceDomain;
use acacia_audio_device::AudioState;
use acacia_audio_device::state::AudioSourceVelocityCache;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::{
    channels::soundfield::AmbisonicOptions, channels::soundfield::AmbisonicSpace,
    state::options::Placement, state::options::PlayOptions,
};
use glam::{Quat, Vec3};

fn scene() -> (App, Entity, AudioClip) {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig {
        buffer_size: 32,
        ..Default::default()
    });
    app.add_plugin(AudioPlugin::without_output());
    app.world
        .register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    let entity = app.world.spawn();
    app.world.add_component(entity, AudioSource3D::default());
    app.world
        .add_component(entity, acacia_ecs::GlobalTransform3D::default());
    app.run_once();
    let clip = AudioClip::buffered(
        [1.0, 0.0, 0.0, 1.0].repeat(4096).into(),
        48_000,
        4,
        4096,
        0.0,
    )
    .with_ambisonic_format(Some(AmbisonicFormat::Ambix))
    .unwrap();
    (app, entity, clip)
}

fn assert_samples(app: &mut App, expected: [f32; 2]) {
    let output = app.world.resource::<AudioState>().render(16).unwrap();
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
        .register_component::<acacia_ecs::GlobalTransform2D>("GlobalTransform2D");
    app.world
        .add_component(entity, acacia_audio_device::AudioSource2D::default());
    app.world.add_component(
        entity,
        acacia_ecs::GlobalTransform2D {
            rotation: std::f32::consts::PI,
            ..Default::default()
        },
    );
    app.run_once();
    let clip = AudioClip::buffered([1.0, 1.0, 0.0, 0.0].repeat(128).into(), 48_000, 4, 128, 0.0)
        .with_ambisonic_format(Some(AmbisonicFormat::Ambix))
        .unwrap();
    app.world
        .resource_mut::<AudioState>()
        .play(
            &clip,
            &PlayOptions {
                placement: Some(Placement::Attached2D(entity)),
                ..Default::default()
            },
        )
        .unwrap();
    assert_samples(&mut app, [0.0, 1.0]);
    app.world
        .get_component_mut::<acacia_ecs::GlobalTransform2D>(entity)
        .unwrap()
        .rotation = 0.0;
    app.run_once();
    assert_samples(&mut app, [1.0, 0.0]);
}

#[test]
fn attached_ambisonic_offsets_survive_entity_rotation_detach_and_reattach() {
    let (mut app, entity, clip) = scene();
    let left = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    app.world
        .get_component_mut::<acacia_ecs::GlobalTransform3D>(entity)
        .unwrap()
        .rotation = left;
    app.run_once();
    let voice = app
        .world
        .resource_mut::<AudioState>()
        .play(
            &clip,
            &PlayOptions {
                placement: Some(Placement::Attached3D(entity)),
                ..Default::default()
            },
        )
        .unwrap();
    // Keep the original component's bookkeeping entry to exercise detachment.
    app.world
        .get_component_mut::<AudioSource3D>(entity)
        .unwrap()
        .instances
        .push(voice);
    assert_samples(&mut app, [1.0, 0.0]);
    app.world
        .resource::<AudioState>()
        .set_ambisonic_rotation(voice, left.inverse())
        .unwrap();
    assert_samples(&mut app, [0.5, 0.5]);
    app.world
        .get_component_mut::<acacia_ecs::GlobalTransform3D>(entity)
        .unwrap()
        .rotation = left * left;
    app.run_once();
    assert_samples(&mut app, [1.0, 0.0]);
    assert!(
        app.world
            .resource::<AudioState>()
            .voice_ambisonic_options(voice)
            .unwrap()
            .unwrap()
            .rotation
            .abs_diff_eq(left.inverse(), 1e-6)
    );

    app.world
        .resource_mut::<AudioState>()
        .set_placement(voice, Placement::At3D(Vec3::ZERO))
        .unwrap();
    app.world
        .get_component_mut::<AudioSource3D>(entity)
        .unwrap()
        .volume = 0.2;
    app.world
        .get_component_mut::<acacia_ecs::GlobalTransform3D>(entity)
        .unwrap()
        .rotation = Quat::IDENTITY;
    app.run_once();
    assert_samples(&mut app, [0.0, 1.0]);
    assert!(
        app.world
            .resource::<AudioState>()
            .tracked_audio_sources
            .is_empty()
    );

    app.world
        .resource_mut::<AudioState>()
        .set_placement(voice, Placement::Attached3D(entity))
        .unwrap();
    app.run_once();
    assert_samples(&mut app, [0.0, 0.2]);
    app.world.despawn(entity);
    app.run_once();
    assert_samples(&mut app, [0.0, 0.0]);
    assert!(app.world.resource::<AudioState>().source_poses.is_empty());
}

#[test]
fn listener_relative_ambisonic_playback_ignores_the_attached_entity_orientation() {
    let (mut app, entity, clip) = scene();
    let left = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let voice = app
        .world
        .resource_mut::<AudioState>()
        .play(
            &clip,
            &PlayOptions {
                placement: Some(Placement::Attached3D(entity)),
                ambisonic: Some(AmbisonicOptions {
                    rotation: left,
                    space: AmbisonicSpace::Listener,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .unwrap();
    assert_samples(&mut app, [1.0, 0.0]);
    app.world
        .get_component_mut::<acacia_ecs::GlobalTransform3D>(entity)
        .unwrap()
        .rotation = left.inverse();
    app.run_once();
    assert_samples(&mut app, [1.0, 0.0]);
    app.world
        .resource::<AudioState>()
        .set_ambisonic_rotation(voice, Quat::IDENTITY)
        .unwrap();
    assert_samples(&mut app, [0.5, 0.5]);
}

#[test]
fn source_rotation_queue_retries_publish_the_latest_observation() {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(tx, &AudioConfig::default());
    let clip = AudioClip::buffered(vec![0.25; 128].into(), 48_000, 4, 32, 0.0);
    let entity = Entity::new(1, 0);
    let voice = state
        .play(
            &clip,
            &PlayOptions {
                placement: Some(Placement::Attached3D(entity)),
                ambisonic: Some(AmbisonicOptions::default()),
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

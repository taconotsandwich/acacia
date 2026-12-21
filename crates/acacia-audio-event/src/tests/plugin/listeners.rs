use super::*;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings};
#[cfg(feature = "dimension-2d")]
use acacia_audio_spatial::AudioListener2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::AudioListener3D;
use acacia_audio_spatial::spatial::ListenerState;
use acacia_audio_spatial::spatial::listeners::AudioListener;
use acacia_audio_spatial::spatial::listeners::MAX_LISTENERS;

fn state(capacity: usize) -> (AudioState, crossbeam_channel::Receiver<AudioCommand>) {
    let (tx, rx) = crossbeam_channel::bounded(capacity);
    (AudioState::new(tx, &AudioMixerSettings::default()), rx)
}

fn candidate(entity: u32, x: f32) -> Candidate {
    Candidate {
        owner: Owner {
            dimension: 0,
            entity: Entity::new(entity, 0),
        },
        listener: AudioListener {
            state: ListenerState {
                position: glam::Vec3::X * x,
                ..Default::default()
            },
            ..Default::default()
        },
        zone_filter: ListenerZoneFilter::default(),
    }
}

#[test]
fn independent_poses_track_velocity_volume_and_weight_without_redundant_commands() {
    let (state, rx) = state(32);
    let mut cache = ListenerSync::default();
    let mut poses = [None; MAX_LISTENERS];
    poses[1] = Some(candidate(1, 0.0));
    poses[7] = Some(Candidate {
        listener: AudioListener {
            volume: 0.25,
            weight: 3.0,
            ..candidate(2, 10.0).listener
        },
        ..candidate(2, 10.0)
    });
    cache.update(&state, poses, 0.5);
    assert_eq!(rx.len(), 2);
    assert_eq!(state.listener(7).unwrap().unwrap().volume, 0.25);
    assert_eq!(state.listener(7).unwrap().unwrap().weight, 3.0);
    assert_eq!(state.listener(1).unwrap().unwrap().state.velocity, glam::Vec3::ZERO);
    rx.try_iter().for_each(drop);
    cache.update(&state, poses, 0.5);
    assert!(rx.is_empty());
    poses[1].as_mut().unwrap().listener.state.position.x = 2.0;
    poses[7].as_mut().unwrap().listener.state.position.x = 9.0;
    cache.update(&state, poses, 0.5);
    assert_eq!(state.listener(1).unwrap().unwrap().state.velocity.x, 4.0);
    assert_eq!(state.listener(7).unwrap().unwrap().state.velocity.x, -2.0);
}

#[test]
fn one_command_queue_eventually_publishes_every_moving_listener_without_velocity_spikes() {
    let (mut state, rx) = state(1);
    let mut cache = ListenerSync::default();
    state.set_master_volume(1.0).unwrap();
    let mut seen = 0u8;
    for frame in 0..24 {
        let poses = std::array::from_fn(|index| Some(candidate(index as u32, frame as f32)));
        cache.update(&state, poses, 0.25);
        for command in rx.try_iter() {
            if let AudioCommand::SetListener {
                index,
                listener: Some(listener),
            } = command
            {
                seen |= 1 << index;
                assert_eq!(listener.state.velocity.x, 4.0);
            }
        }
    }
    assert_eq!(seen, 255);
    assert_eq!(state.listeners().iter().count(), 8);
}

#[test]
fn replacement_clears_once_then_retries_the_new_owner_without_old_velocity() {
    let (state, rx) = state(1);
    let mut cache = ListenerSync::default();
    let mut poses = [None; MAX_LISTENERS];
    poses[3] = Some(candidate(1, 0.0));
    cache.update(&state, poses, 0.1);
    rx.try_iter().for_each(drop);
    poses[3] = Some(candidate(2, 50.0));
    cache.update(&state, poses, 0.1);
    assert!(matches!(
        rx.recv().unwrap(),
        AudioCommand::SetListener {
            index: 3,
            listener: None
        }
    ));
    assert!(state.listener(3).unwrap().is_none());
    cache.update(&state, poses, 0.1);
    let AudioCommand::SetListener {
        index: 3,
        listener: Some(listener),
    } = rx.recv().unwrap()
    else {
        panic!("new owner")
    };
    assert_eq!(listener.state.position.x, 50.0);
    assert_eq!(listener.state.velocity, glam::Vec3::ZERO);
    cache.update(&state, poses, 0.1);
    assert!(rx.is_empty());
    poses[3] = None;
    cache.update(&state, poses, 0.1);
    assert!(state.listener(3).unwrap().is_none());
    assert!(state.listener(0).unwrap().is_some());
}

#[test]
fn invalid_components_cannot_claim_an_index() {
    let mut poses = [None; MAX_LISTENERS];
    collect(&mut poses, 8, candidate(1, 0.0));
    collect(&mut poses, 2, candidate(2, f32::NAN));
    let mut invalid = candidate(3, 0.0);
    invalid.listener.weight = -1.0;
    collect(&mut poses, 2, invalid);
    assert!(poses.iter().all(Option::is_none));
}

#[test]
fn scene_queries_resolve_duplicate_indices_and_remove_only_owned_listeners() {
    let mut app = App::new();
    app.world.register_component::<AudioListener3D>("AudioListener3D");
    app.world.register_component::<AudioListener2D>("AudioListener2D");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    let (state, rx) = state(64);
    state.set_listener(6, Some(candidate(99, 99.0).listener)).unwrap();
    app.add_resource(state.into_audio());
    install(&mut app);
    let a = app.world.spawn();
    let b = app.world.spawn();
    for (entity, x) in [(a, 1.0), (b, 2.0)] {
        app.world.add_component(
            entity,
            AudioListener3D {
                index: 7,
                volume: 0.5,
                weight: 2.0,
                ..Default::default()
            },
        );
        app.world.add_component(
            entity,
            acacia_ecs::Transform3D::identity()
                .with_local_position(glam::Vec3::X * x)
                .to_world(),
        );
    }
    let c = app.world.spawn();
    app.world.add_component(
        c,
        AudioListener2D {
            index: 7,
            ..Default::default()
        },
    );
    app.world.add_component(
        c,
        acacia_ecs::Transform2D::identity()
            .with_local_position(glam::Vec2::X * 3.0)
            .to_world(),
    );
    app.run_once();
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>())
            .listener(7)
            .unwrap()
            .unwrap()
            .state
            .position
            .x,
        1.0
    );
    app.world.set_active(a, false);
    app.world.propagate_active_hierarchy();
    app.run_once();
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>())
            .listener(7)
            .unwrap()
            .unwrap()
            .state
            .position
            .x,
        2.0
    );
    app.world.despawn(b);
    app.run_once();
    let listener = AudioState::of(&app.world.resource::<Audio>())
        .listener(7)
        .unwrap()
        .unwrap();
    assert_eq!(listener.state.position.x, 3.0);
    assert_eq!(listener.state.forward, glam::Vec3::NEG_Z);
    app.world.get_component_mut::<AudioListener2D>(c).unwrap().index = 3;
    app.run_once();
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .listener(7)
            .unwrap()
            .is_none()
    );
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .listener(3)
            .unwrap()
            .is_some()
    );
    app.world.despawn(c);
    app.run_once();
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    assert!(audio.listener(3).unwrap().is_none());
    assert_eq!(audio.listener(6).unwrap().unwrap().state.position.x, 99.0);
    assert!(audio.listener(0).unwrap().is_some());
    assert!(rx.try_iter().any(|command| matches!(
        command,
        AudioCommand::SetListener {
            index: 7,
            listener: None
        }
    )));
}

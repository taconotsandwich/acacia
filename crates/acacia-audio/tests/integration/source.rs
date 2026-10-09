//! Audio sources: the 2D and 3D halves stay independent. Settings writes live
//! in `source_settings.rs`.

use acacia_audio::ffi::{
    acacia_audio_source2d_add, acacia_audio_source2d_play, acacia_audio_source2d_stop_all,
    acacia_audio_source3d_add, acacia_audio_source3d_pause_all, acacia_audio_source3d_play,
    acacia_audio_source3d_resume_all, acacia_audio_source3d_stop_all,
};
use acacia_audio::{
    AttenuationModel, AudioCommand, AudioSource2D, AudioSource3D, AudioSourceDomain,
    AudioSourceKey, AudioSourceSettings, AudioState, VoiceId,
};
use acacia_ecs::{GlobalTransform2D, GlobalTransform3D};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};
use glam::{Vec2, Vec3};

use super::support::{
    kept, make_audio_handle, source_world, source_world_with_queue_capacity, written,
};

#[path = "source_settings.rs"]
mod settings;

/// Starts the entity's 3D source for `asset` with no spatializer, preset or markers.
fn start3d(entity: FfiEntity, asset: u64, out: Out<'_, u32>) -> StatusCode {
    // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
    unsafe {
        acacia_audio_source3d_play(
            entity,
            asset,
            None,
            std::ptr::null(),
            0,
            None,
            std::ptr::null(),
            0,
            None,
            None,
            None,
            std::ptr::null(),
            0,
            out,
        )
    }
}

/// Starts the entity's 2D source for `asset` with no spatializer, preset or markers.
fn start2d(entity: FfiEntity, asset: u64, out: Out<'_, u32>) -> StatusCode {
    // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
    unsafe {
        acacia_audio_source2d_play(
            entity,
            asset,
            None,
            std::ptr::null(),
            0,
            None,
            std::ptr::null(),
            0,
            None,
            None,
            None,
            std::ptr::null(),
            0,
            out,
        )
    }
}

/// The voice the entity's 3D source starts for `asset`.
fn play3d(entity: FfiEntity, asset: u64) -> Result<u32, StatusCode> {
    written(|out| start3d(entity, asset, out))
}

/// The voice the entity's 2D source starts for `asset`.
fn play2d(entity: FfiEntity, asset: u64) -> Result<u32, StatusCode> {
    written(|out| start2d(entity, asset, out))
}

fn key(entity: acacia_core::Entity, domain: AudioSourceDomain) -> AudioSourceKey {
    AudioSourceKey { entity, domain }
}

#[test]
fn source_add_creates_only_requested_domain() {
    let (mut world, _rx) = source_world();
    enter_world(&mut world, |scope| {
        let source2d_entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let source2d = acacia_core::Entity::from(source2d_entity);
        assert_eq!(acacia_audio_source2d_add(source2d_entity), StatusCode::Ok);
        scope.with_mut(|world| assert!(world.get_component::<AudioSource2D>(source2d).is_some()));
        scope.with_mut(|world| assert!(world.get_component::<AudioSource3D>(source2d).is_none()));

        let source3d_entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let source3d = acacia_core::Entity::from(source3d_entity);
        assert_eq!(acacia_audio_source3d_add(source3d_entity), StatusCode::Ok);
        scope.with_mut(|world| assert!(world.get_component::<AudioSource3D>(source3d).is_some()));
        scope.with_mut(|world| assert!(world.get_component::<AudioSource2D>(source3d).is_none()));
    })
    .expect("no world is bound");
}

#[test]
fn source3d_play_tracks_domain_and_world_position() {
    let (mut world, rx) = source_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            world.add_component(
                e,
                AudioSource3D {
                    settings: AudioSourceSettings {
                        volume: 0.35,
                        playback_rate: 1.25,
                        pan: 0.4,
                        min_distance: 3.0,
                        max_distance: 42.0,
                        attenuation_model: AttenuationModel::Logarithmic,
                        loop_enabled: true,
                        ..Default::default()
                    },
                },
            );
        });
        scope.with_mut(|world| {
            world.add_component(
                e,
                GlobalTransform3D {
                    position: Vec3::new(1.0, 2.0, 3.0),
                    ..Default::default()
                },
            );
        });

        let handle = make_audio_handle();
        let voice_id = play3d(entity, handle).unwrap();

        scope.with_mut(|world| {
            let source = world.get_component::<AudioSource3D>(e).unwrap();
            assert_eq!(source.instances, vec![VoiceId(voice_id)]);
        });
        scope.with_mut(|world| {
            let state = world.resource::<AudioState>();
            assert_eq!(
                state
                    .tracked_audio_sources
                    .get(&key(e, AudioSourceDomain::Source3D)),
                Some(&vec![VoiceId(voice_id)])
            );
            assert!(
                !state
                    .tracked_audio_sources
                    .contains_key(&key(e, AudioSourceDomain::Source2D))
            );
        });

        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice { start, .. } => {
                assert_eq!(start.volume, 0.35);
                assert_eq!(start.playback_rate, 1.25);
                assert_eq!(start.pan, 0.4);
                assert!(start.looping);
                let spatial = start.spatial.unwrap();
                assert_eq!(spatial.position, Vec3::new(1.0, 2.0, 3.0));
                assert_eq!(spatial.min_distance, 3.0);
                assert_eq!(spatial.max_distance, 42.0);
                assert!(matches!(
                    *spatial.attenuation_model,
                    AttenuationModel::Logarithmic
                ));
            }
            other => panic!("expected PlayVoice command, got {other:?}"),
        }
    })
    .expect("no world is bound");
}

#[test]
fn source2d_play_tracks_domain_and_projects_world_position() {
    let (mut world, rx) = source_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            world.add_component(
                e,
                AudioSource2D {
                    settings: AudioSourceSettings {
                        volume: 0.45,
                        playback_rate: 0.9,
                        pan: -0.2,
                        min_distance: 2.0,
                        max_distance: 24.0,
                        attenuation_model: AttenuationModel::Inverse,
                        ..Default::default()
                    },
                },
            );
        });
        scope.with_mut(|world| {
            world.add_component(
                e,
                GlobalTransform2D {
                    position: Vec2::new(5.0, 6.0),
                    ..Default::default()
                },
            );
        });

        let handle = make_audio_handle();
        let voice_id = play2d(entity, handle).unwrap();

        scope.with_mut(|world| {
            let source = world.get_component::<AudioSource2D>(e).unwrap();
            assert_eq!(source.instances, vec![VoiceId(voice_id)]);
        });
        scope.with_mut(|world| {
            let state = world.resource::<AudioState>();
            assert_eq!(
                state
                    .tracked_audio_sources
                    .get(&key(e, AudioSourceDomain::Source2D)),
                Some(&vec![VoiceId(voice_id)])
            );
            assert!(
                !state
                    .tracked_audio_sources
                    .contains_key(&key(e, AudioSourceDomain::Source3D))
            );
        });

        let command = rx.try_recv().unwrap();
        match command {
            AudioCommand::PlayVoice { start, .. } => {
                assert_eq!(start.volume, 0.45);
                assert_eq!(start.playback_rate, 0.9);
                assert_eq!(start.pan, -0.2);
                let spatial = start.spatial.unwrap();
                assert_eq!(spatial.position, Vec3::new(5.0, 6.0, 0.0));
                assert_eq!(spatial.min_distance, 2.0);
                assert_eq!(spatial.max_distance, 24.0);
                assert!(matches!(
                    *spatial.attenuation_model,
                    AttenuationModel::Inverse
                ));
            }
            other => panic!("expected PlayVoice command, got {other:?}"),
        }
    })
    .expect("no world is bound");
}

#[test]
fn source_stop_all_only_clears_matching_domain() {
    let (mut world, rx) = source_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, AudioSource3D::default()));
        scope.with_mut(|world| world.add_component(e, AudioSource2D::default()));
        scope.with_mut(|world| {
            world.add_component(
                e,
                GlobalTransform3D {
                    position: Vec3::new(1.0, 0.0, 0.0),
                    ..Default::default()
                },
            );
        });
        scope.with_mut(|world| {
            world.add_component(
                e,
                GlobalTransform2D {
                    position: Vec2::new(2.0, 0.0),
                    ..Default::default()
                },
            );
        });

        let handle = make_audio_handle();
        let voice3d = play3d(entity, handle).unwrap();
        assert!(play2d(entity, handle).is_ok());

        while rx.try_recv().is_ok() {}

        assert_eq!(acacia_audio_source2d_stop_all(entity, 50), StatusCode::Ok);

        let mut stop_count = 0;
        while let Ok(command) = rx.try_recv() {
            if matches!(command, AudioCommand::StopVoice { .. }) {
                stop_count += 1;
            }
        }
        assert_eq!(stop_count, 1);

        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<AudioSource3D>(e).unwrap().instances,
                vec![VoiceId(voice3d)]
            );
        });
        scope.with_mut(|world| {
            assert!(
                world
                    .get_component::<AudioSource2D>(e)
                    .unwrap()
                    .instances
                    .is_empty()
            );
        });

        scope.with_mut(|world| {
            let state = world.resource::<AudioState>();
            assert_eq!(state.voice_pool.virtual_count(), 1);
            assert_eq!(
                state
                    .tracked_audio_sources
                    .get(&key(e, AudioSourceDomain::Source3D)),
                Some(&vec![VoiceId(voice3d)])
            );
            assert!(
                !state
                    .tracked_audio_sources
                    .contains_key(&key(e, AudioSourceDomain::Source2D))
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn source_bulk_pause_and_resume_retries_skip_completed_voices() {
    let (mut world, rx) = source_world_with_queue_capacity(1);
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, AudioSource3D::default()));
        let handle = make_audio_handle();
        let first = play3d(entity, handle).unwrap();
        rx.try_recv().expect("drain the first play command");
        let second = play3d(entity, handle).unwrap();
        rx.try_recv().expect("drain the second play command");

        assert_eq!(
            acacia_audio_source3d_pause_all(entity),
            StatusCode::PoolFull
        );
        assert!(matches!(
            rx.try_recv(),
            Ok(AudioCommand::PauseVoice { voice_id }) if voice_id == VoiceId(first)
        ));
        assert_eq!(acacia_audio_source3d_pause_all(entity), StatusCode::Ok);
        assert!(matches!(
            rx.try_recv(),
            Ok(AudioCommand::PauseVoice { voice_id }) if voice_id == VoiceId(second)
        ));

        assert_eq!(
            acacia_audio_source3d_resume_all(entity),
            StatusCode::PoolFull
        );
        assert!(matches!(
            rx.try_recv(),
            Ok(AudioCommand::ResumeVoice { voice_id }) if voice_id == VoiceId(first)
        ));
        assert_eq!(acacia_audio_source3d_resume_all(entity), StatusCode::Ok);
        assert!(matches!(
            rx.try_recv(),
            Ok(AudioCommand::ResumeVoice { voice_id }) if voice_id == VoiceId(second)
        ));

        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<AudioState>()
                    .diagnostics()
                    .commands_dropped,
                2
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn source_stop_all_commits_successful_prefix_before_queue_full_retry() {
    let (mut world, rx) = source_world_with_queue_capacity(1);
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, AudioSource3D::default()));
        let handle = make_audio_handle();
        let first = play3d(entity, handle).unwrap();
        rx.try_recv().expect("drain the first play command");
        let second = play3d(entity, handle).unwrap();
        rx.try_recv().expect("drain the second play command");

        assert_eq!(
            acacia_audio_source3d_stop_all(entity, 0),
            StatusCode::PoolFull
        );
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<AudioSource3D>(e).unwrap().instances,
                vec![VoiceId(second)]
            );
        });
        assert!(matches!(
            rx.try_recv(),
            Ok(AudioCommand::StopVoice { voice_id, .. }) if voice_id == VoiceId(first)
        ));

        assert_eq!(acacia_audio_source3d_stop_all(entity, 0), StatusCode::Ok);
        scope.with_mut(|world| {
            assert!(
                world
                    .get_component::<AudioSource3D>(e)
                    .unwrap()
                    .instances
                    .is_empty()
            );
        });
        assert!(matches!(
            rx.try_recv(),
            Ok(AudioCommand::StopVoice { voice_id, .. }) if voice_id == VoiceId(second)
        ));
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<AudioState>()
                    .voice_pool
                    .virtual_voices
                    .is_empty()
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn a_disabled_source_refuses_to_play_in_both_domains() {
    let (mut world, rx) = source_world();
    enter_world(&mut world, |scope| {
        let entity3d = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let entity2d = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e3d = acacia_core::Entity::from(entity3d);
        let e2d = acacia_core::Entity::from(entity2d);
        scope.with_mut(|world| world.add_component(e3d, AudioSource3D::default()));
        scope.with_mut(|world| world.add_component(e2d, AudioSource2D::default()));
        scope.with_mut(|world| assert!(world.set_component_enabled::<AudioSource3D>(e3d, false)));
        scope.with_mut(|world| assert!(world.set_component_enabled::<AudioSource2D>(e2d, false)));

        let handle = make_audio_handle();
        let played3d = kept(u32::MAX, |out| start3d(entity3d, handle, out));
        let played2d = kept(u32::MAX, |out| start2d(entity2d, handle, out));

        assert_eq!(played3d, (StatusCode::InvalidArgument, u32::MAX));
        assert_eq!(played2d, (StatusCode::InvalidArgument, u32::MAX));
        scope.with_mut(|world| {
            assert!(
                world
                    .get_component::<AudioSource3D>(e3d)
                    .unwrap()
                    .instances
                    .is_empty()
            );
        });
        scope.with_mut(|world| {
            assert!(
                world
                    .get_component::<AudioSource2D>(e2d)
                    .unwrap()
                    .instances
                    .is_empty()
            );
        });
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<AudioState>()
                    .tracked_audio_sources
                    .is_empty()
            );
        });
        assert!(
            rx.try_recv().is_err(),
            "a disabled source must not start a voice"
        );
    })
    .expect("no world is bound");
}

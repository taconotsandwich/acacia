use acacia_audio::ffi::{
    acacia_audio_voice_attach, acacia_audio_voice_key_off, acacia_audio_voice_set_position2d,
    acacia_audio_voice_set_position3d,
};
use acacia_audio::{AudioClip, AudioCommand, AudioState, PlayOptions, VoiceId};
use acacia_ecs::{GlobalTransform2D, GlobalTransform3D};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiVec2, FfiVec3, StatusCode};
use glam::Vec3;
use std::sync::Arc;

#[test]
fn voice_attachment_can_change_dimension_and_return_to_a_fixed_position() {
    let (mut world, rx) = super::support::source_world();
    let clip = AudioClip::buffered(Arc::from([0.25; 480]), 48_000, 1, 480, 0.01);
    let voice = world
        .resource_mut::<AudioState>()
        .play(&clip, &PlayOptions::default())
        .unwrap();
    rx.recv().unwrap();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            world.add_component(native_entity, GlobalTransform3D::default());
            world.add_component(native_entity, GlobalTransform2D::default());
        });

        for dimension in [3, 2] {
            assert_eq!(
                acacia_audio_voice_attach(voice.0, entity, dimension),
                StatusCode::Ok
            );
            scope.with_mut(|world| {
                let tracked = &world.resource::<AudioState>().tracked_audio_sources;
                assert_eq!(tracked.len(), 1);
                assert_eq!(tracked.values().next().unwrap(), &[voice]);
            });
            assert!(
                matches!(rx.recv().unwrap(), AudioCommand::SetVoicePosition { voice_id, .. } if voice_id == voice)
            );
        }

        let position = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        assert_eq!(
            acacia_audio_voice_set_position3d(voice.0, position),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<AudioState>()
                    .tracked_audio_sources
                    .is_empty()
            );
        });
        assert!(
            matches!(rx.recv().unwrap(), AudioCommand::SetVoicePosition { position, .. } if position == Vec3::new(1.0, 2.0, 3.0))
        );
        assert_eq!(
            acacia_audio_voice_set_position2d(voice.0, FfiVec2 { x: 4.0, y: 5.0 }),
            StatusCode::Ok
        );
        assert!(
            matches!(rx.recv().unwrap(), AudioCommand::SetVoicePosition { position, .. } if position == Vec3::new(4.0, 5.0, 0.0))
        );
    })
    .expect("no world is bound");
}

#[test]
fn invalid_placement_leaves_the_queue_and_attachment_unchanged() {
    let (mut world, rx) = super::support::source_world();
    let clip = AudioClip::buffered(Arc::from([0.25; 480]), 48_000, 1, 480, 0.01);
    let voice = world
        .resource_mut::<AudioState>()
        .play(&clip, &PlayOptions::default())
        .unwrap();
    rx.recv().unwrap();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_audio_voice_attach(voice.0, entity, 3),
            StatusCode::InvalidArgument
        );
        scope.with_mut(|world| {
            world.add_component(
                acacia_core::Entity::from(entity),
                GlobalTransform3D::default(),
            );
        });
        assert_eq!(
            acacia_audio_voice_attach(voice.0, entity, 3),
            StatusCode::Ok
        );
        rx.recv().unwrap();

        assert_eq!(
            acacia_audio_voice_set_position3d(
                voice.0,
                FfiVec3 {
                    x: f32::NAN,
                    y: 0.0,
                    z: 0.0
                }
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_position2d(
                voice.0,
                FfiVec2 {
                    x: 0.0,
                    y: f32::INFINITY
                }
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_attach(voice.0, entity, 1),
            StatusCode::InvalidArgument
        );
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<AudioState>().tracked_audio_sources.len(),
                1
            );
        });
        assert!(rx.is_empty());
    })
    .expect("no world is bound");
}

#[test]
fn key_off_propagates_commands_backpressure_and_missing_world() {
    let (mut world, rx) = super::support::voice_world();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_voice_key_off(42), StatusCode::Ok);
        assert!(matches!(
            rx.recv().unwrap(),
            AudioCommand::KeyOffVoice {
                voice_id: VoiceId(42)
            }
        ));
        drop(rx);
        assert_eq!(acacia_audio_voice_key_off(42), StatusCode::PoolFull);
    })
    .expect("no world is bound");
    assert_eq!(acacia_audio_voice_key_off(42), StatusCode::InternalError);
}

use acacia_audio::{Audio, AudioClip, AudioCommand, AudioPlayOptions, AudioVoiceId, engine::AudioState};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_ffi::device::placement::{
    PLACEMENT_AT_2D, PLACEMENT_AT_3D, PLACEMENT_ATTACHED_2D, PLACEMENT_ATTACHED_3D,
};
use acacia_audio_ffi::ffi_types::FfiAudioPlacement;
use acacia_audio_ffi::{
    FfiAudioPlayOptions, acacia_audio_source2d_add, acacia_audio_source2d_play, acacia_audio_source2d_set_sound,
    acacia_audio_source3d_add, acacia_audio_source3d_play, acacia_audio_source3d_set_sound, acacia_audio_voice_key_off,
    acacia_audio_voice_set_placement,
};
use acacia_ecs::{WorldTransform2D, WorldTransform3D};
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use glam::Vec3;
use std::sync::Arc;

#[test]
fn voice_attachment_can_change_dimension_and_return_to_a_fixed_position() {
    let (mut world, rx) = super::support::source_world();
    let clip = AudioClip::buffered(Arc::from([0.25; 480]), 48_000, 1, 480, 0.01);
    let voice = AudioState::of_mut(&mut world.resource_mut::<Audio>())
        .play(&clip, &AudioPlayOptions::default())
        .unwrap();
    rx.recv().unwrap();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            world.add_component(native_entity, WorldTransform3D::default());
            world.add_component(native_entity, WorldTransform2D::default());
        });

        for kind in [PLACEMENT_ATTACHED_3D, PLACEMENT_ATTACHED_2D] {
            let placement = FfiAudioPlacement {
                entity,
                kind,
                ..Default::default()
            };
            assert_eq!(
                acacia_audio_voice_set_placement(voice.raw(), Some(&placement)),
                StatusCode::Ok
            );
            scope.with_mut(|world| {
                let audio = world.resource::<Audio>();
                let tracked = &AudioState::of(&audio).tracked_audio_sources;
                assert_eq!(tracked.len(), 1);
                assert_eq!(tracked.values().next().unwrap(), &[voice]);
            });
            assert!(
                matches!(rx.recv().unwrap(), AudioCommand::SetVoicePosition { voice_id, .. } if voice_id == voice)
            );
        }

        let position = FfiAudioPlacement {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            kind: PLACEMENT_AT_3D,
            ..Default::default()
        };
        assert_eq!(
            acacia_audio_voice_set_placement(voice.raw(), Some(&position)),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            assert!(
                AudioState::of(&world.resource::<Audio>())
                    .tracked_audio_sources
                    .is_empty()
            );
        });
        assert!(
            matches!(rx.recv().unwrap(), AudioCommand::SetVoicePosition { position, .. } if position == Vec3::new(1.0, 2.0, 3.0))
        );
        let position_2d = FfiAudioPlacement {
            x: 4.0,
            y: 5.0,
            kind: PLACEMENT_AT_2D,
            ..Default::default()
        };
        assert_eq!(
            acacia_audio_voice_set_placement(voice.raw(), Some(&position_2d)),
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
    let voice = AudioState::of_mut(&mut world.resource_mut::<Audio>())
        .play(&clip, &AudioPlayOptions::default())
        .unwrap();
    rx.recv().unwrap();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let attached_3d = FfiAudioPlacement {
            entity,
            kind: PLACEMENT_ATTACHED_3D,
            ..Default::default()
        };
        assert_eq!(
            acacia_audio_voice_set_placement(voice.raw(), Some(&attached_3d)),
            StatusCode::InvalidArgument
        );
        scope.with_mut(|world| {
            world.add_component(acacia_core::Entity::from(entity), WorldTransform3D::default());
        });
        assert_eq!(
            acacia_audio_voice_set_placement(voice.raw(), Some(&attached_3d)),
            StatusCode::Ok
        );
        rx.recv().unwrap();

        assert_eq!(
            acacia_audio_voice_set_placement(
                voice.raw(),
                Some(&FfiAudioPlacement {
                    x: f32::NAN,
                    kind: PLACEMENT_AT_3D,
                    ..Default::default()
                })
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_placement(
                voice.raw(),
                Some(&FfiAudioPlacement {
                    y: f32::INFINITY,
                    kind: PLACEMENT_AT_2D,
                    ..Default::default()
                })
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_placement(
                voice.raw(),
                Some(&FfiAudioPlacement {
                    kind: 0,
                    ..Default::default()
                })
            ),
            StatusCode::InvalidArgument
        );
        scope.with_mut(|world| {
            assert_eq!(
                AudioState::of(&world.resource::<Audio>()).tracked_audio_sources.len(),
                1
            );
        });
        assert!(rx.is_empty());
    })
    .expect("no world is bound");
}

#[test]
fn source_play_rejects_placement_in_play_options() {
    let (mut world, rx) = super::support::source_world();
    enter_world(&mut world, |scope| {
        let clip = super::support::make_audio_handle();
        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            world.add_component(native_entity, WorldTransform3D::default());
            world.add_component(native_entity, WorldTransform2D::default());
        });
        assert_eq!(acacia_audio_source3d_add(entity), StatusCode::Ok);
        assert_eq!(acacia_audio_source3d_set_sound(entity, clip), StatusCode::Ok);
        assert_eq!(acacia_audio_source2d_add(entity), StatusCode::Ok);
        assert_eq!(acacia_audio_source2d_set_sound(entity, clip), StatusCode::Ok);

        let options = FfiAudioPlayOptions {
            flags: 1 << 18,
            placement: FfiAudioPlacement {
                x: 1.0,
                y: 2.0,
                z: 3.0,
                kind: PLACEMENT_AT_3D,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut voice = 0;
        // SAFETY: pointer/length pairs are null with zero length.
        unsafe {
            assert_eq!(
                acacia_audio_source3d_play(
                    entity,
                    0,
                    Some(&options),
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
                    Out::from(&mut voice),
                ),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_source2d_play(
                    entity,
                    0,
                    Some(&options),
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
                    Out::from(&mut voice),
                ),
                StatusCode::InvalidArgument
            );
        }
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
                voice_id
            } if voice_id == AudioVoiceId::from_raw(42)
        ));
        drop(rx);
        assert_eq!(acacia_audio_voice_key_off(42), StatusCode::PoolFull);
    })
    .expect("no world is bound");
    assert_eq!(acacia_audio_voice_key_off(42), StatusCode::InternalError);
}

//! Listener volume, index and weight, including the deferred read-through path.

use acacia_audio::{AudioListener2D, AudioListener3D};
use acacia_audio_ffi::{
    acacia_audio_listener2d_get_index, acacia_audio_listener2d_get_weight, acacia_audio_listener2d_get_zone_layers,
    acacia_audio_listener2d_set_index, acacia_audio_listener2d_set_volume, acacia_audio_listener2d_set_weight,
    acacia_audio_listener2d_set_zone_layers, acacia_audio_listener3d_get_index, acacia_audio_listener3d_get_volume,
    acacia_audio_listener3d_get_weight, acacia_audio_listener3d_get_zone_layers, acacia_audio_listener3d_set_index,
    acacia_audio_listener3d_set_volume, acacia_audio_listener3d_set_weight, acacia_audio_listener3d_set_zone_layers,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};

use super::support::{audio_world, reset_dispatch_state};

#[test]
fn deferred_listener_indices_and_weights_are_isolated_by_component_and_validated() {
    reset_dispatch_state();
    let (mut world, _rx) = audio_world();
    world.register_component::<AudioListener3D>("AudioListener3D");
    world.register_component::<AudioListener2D>("AudioListener2D");
    let entity = world.spawn();
    world.add_component(entity, AudioListener3D::default());
    world.add_component(entity, AudioListener2D::default());
    let ffi = entity.into();
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();
        assert_eq!(acacia_audio_listener3d_set_index(ffi, 7), StatusCode::Ok);
        assert_eq!(acacia_audio_listener2d_set_index(ffi, 2), StatusCode::Ok);
        assert_eq!(acacia_audio_listener3d_set_weight(ffi, 3.0), StatusCode::Ok);
        assert_eq!(acacia_audio_listener2d_set_weight(ffi, 0.0), StatusCode::Ok);
        assert_eq!(acacia_audio_listener3d_set_volume(ffi, 0.5), StatusCode::Ok);
        assert_eq!(acacia_audio_listener3d_set_index(ffi, 8), StatusCode::InvalidArgument);
        assert_eq!(acacia_audio_listener2d_set_index(ffi, 255), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_listener3d_set_weight(ffi, f32::NAN),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_listener2d_set_weight(ffi, -1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            (
                acacia_audio_listener3d_get_index(ffi),
                acacia_audio_listener2d_get_index(ffi)
            ),
            (7, 2)
        );
        assert_eq!(
            (
                acacia_audio_listener3d_get_weight(ffi),
                acacia_audio_listener2d_get_weight(ffi)
            ),
            (3.0, 0.0)
        );
        assert_eq!(acacia_audio_listener3d_get_volume(ffi), 0.5);
        scope.with_mut(|world| {
            assert_eq!(world.get_component::<AudioListener3D>(entity).unwrap().index, 0);
            assert_eq!(world.get_component::<AudioListener2D>(entity).unwrap().weight, 1.0);
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            let a = world.get_component::<AudioListener3D>(entity).unwrap();
            assert_eq!((a.index, a.weight, a.volume), (7, 3.0, 0.5));
            let b = world.get_component::<AudioListener2D>(entity).unwrap();
            assert_eq!((b.index, b.weight, b.volume), (2, 0.0, 1.0));
        });
        assert_eq!(acacia_audio_listener3d_set_index(ffi, 4), StatusCode::Ok);
        assert_eq!(acacia_audio_listener2d_set_weight(ffi, 2.0), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(world.get_component::<AudioListener3D>(entity).unwrap().index, 4);
            assert_eq!(world.get_component::<AudioListener2D>(entity).unwrap().weight, 2.0);
            world.despawn(entity);
        });
        assert_eq!(acacia_audio_listener3d_get_index(ffi), -1);
        assert!(acacia_audio_listener2d_get_weight(ffi).is_nan());
        assert_eq!(acacia_audio_listener3d_set_index(ffi, 3), StatusCode::ComponentNotFound);
        reset_dispatch_state();
    })
    .expect("no world is bound");
    assert_eq!(acacia_audio_listener2d_get_index(ffi), -1);
    assert_eq!(acacia_audio_listener3d_set_weight(ffi, 1.0), StatusCode::InternalError);
}

#[test]
fn listener_get_volume_returns_value() {
    let (mut world, _rx) = audio_world();
    world.register_component::<AudioListener3D>("AudioListener3D");
    enter_world(&mut world, |_| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            w.add_component(
                e,
                AudioListener3D {
                    volume: 0.6,
                    ..Default::default()
                },
            );
        });

        assert!((acacia_audio_listener3d_get_volume(entity) - 0.6).abs() < f32::EPSILON);
    })
    .expect("no world is bound");
}

#[test]
fn listener_get_volume_no_component_returns_nan() {
    let (mut world, _rx) = audio_world();
    enter_world(&mut world, |_| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        assert!(acacia_audio_listener3d_get_volume(entity).is_nan());
    })
    .expect("no world is bound");
}

#[test]
fn listener_set_volume_updates_component() {
    let (mut world, _rx) = audio_world();
    world.register_component::<AudioListener3D>("AudioListener3D");
    enter_world(&mut world, |_| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            w.add_component(e, AudioListener3D::default());
        });

        let status = acacia_audio_listener3d_set_volume(entity, 0.3);
        assert_eq!(status, StatusCode::Ok);
        assert!((acacia_audio_listener3d_get_volume(entity) - 0.3).abs() < f32::EPSILON);
    })
    .expect("no world is bound");
}

#[test]
fn deferred_listener_volume_reads_through_and_flushes() {
    reset_dispatch_state();
    let (mut world, _rx) = audio_world();
    world.register_component::<AudioListener3D>("AudioListener3D");
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            world.add_component(
                e,
                AudioListener3D {
                    volume: 0.25,
                    ..Default::default()
                },
            )
        });

        enter_deferred();
        begin_script_overlay();

        assert_eq!(acacia_audio_listener3d_set_volume(entity, 0.75), StatusCode::Ok);
        assert!((acacia_audio_listener3d_get_volume(entity) - 0.75).abs() < f32::EPSILON);
        scope.with_mut(|world| {
            assert!((world.get_component::<AudioListener3D>(e).unwrap().volume - 0.25).abs() < f32::EPSILON);
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            assert!((world.get_component::<AudioListener3D>(e).unwrap().volume - 0.75).abs() < f32::EPSILON);
        });

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn listener_volume_accepts_zero_and_refuses_negative_or_non_finite_values() {
    let (mut world, _rx) = audio_world();
    world.register_component::<AudioListener3D>("AudioListener3D");
    world.register_component::<AudioListener2D>("AudioListener2D");
    let entity = world.spawn();
    world.add_component(entity, AudioListener3D::default());
    world.add_component(entity, AudioListener2D::default());
    let ffi = entity.into();
    enter_world(&mut world, |scope| {
        for set in [acacia_audio_listener3d_set_volume, acacia_audio_listener2d_set_volume] {
            assert_eq!(set(ffi, 0.0), StatusCode::Ok);
            for volume in [-1.0, -f32::MIN_POSITIVE, f32::NAN, f32::INFINITY] {
                assert_eq!(set(ffi, volume), StatusCode::InvalidArgument, "{volume}");
                assert_eq!(peek_last_error(), "listener volume must be non-negative and finite");
            }
        }
        scope.with_mut(|world| {
            assert_eq!(world.get_component::<AudioListener3D>(entity).unwrap().volume, 0.0);
            assert_eq!(world.get_component::<AudioListener2D>(entity).unwrap().volume, 0.0);
        });
    })
    .expect("no world is bound");
}

#[test]
fn listener_set_volume_no_component_returns_not_found() {
    let (mut world, _rx) = audio_world();
    enter_world(&mut world, |_| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let status = acacia_audio_listener3d_set_volume(entity, 0.5);
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn listener2d_and_listener3d_zone_layers_round_trip_and_respect_deferred_overlay() {
    reset_dispatch_state();
    let (mut world, _rx) = audio_world();
    world.register_component::<AudioListener3D>("AudioListener3D");
    world.register_component::<AudioListener2D>("AudioListener2D");
    let entity = world.spawn();
    world.add_component(entity, AudioListener3D::default());
    world.add_component(entity, AudioListener2D::default());
    let ffi = entity.into();

    enter_world(&mut world, |scope| {
        let mut mask_3d = 0u32;
        let mut mask_2d = 0u32;
        assert_eq!(
            acacia_audio_listener3d_get_zone_layers(ffi, Out::from(&mut mask_3d)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_listener2d_get_zone_layers(ffi, Out::from(&mut mask_2d)),
            StatusCode::Ok
        );
        assert_eq!(mask_3d, u32::MAX);
        assert_eq!(mask_2d, u32::MAX);

        enter_deferred();
        begin_script_overlay();
        assert_eq!(acacia_audio_listener3d_set_zone_layers(ffi, 0b1010), StatusCode::Ok);
        assert_eq!(acacia_audio_listener2d_set_zone_layers(ffi, 0b0101), StatusCode::Ok);
        assert_eq!(
            acacia_audio_listener3d_get_zone_layers(ffi, Out::from(&mut mask_3d)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_listener2d_get_zone_layers(ffi, Out::from(&mut mask_2d)),
            StatusCode::Ok
        );
        assert_eq!(mask_3d, 0b1010);
        assert_eq!(mask_2d, 0b0101);
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<AudioListener3D>(entity)
                    .unwrap()
                    .zone_layers
                    .value(),
                u32::MAX
            );
            assert_eq!(
                world
                    .get_component::<AudioListener2D>(entity)
                    .unwrap()
                    .zone_layers
                    .value(),
                u32::MAX
            );
        });
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<AudioListener3D>(entity)
                    .unwrap()
                    .zone_layers
                    .value(),
                0b1010
            );
            assert_eq!(
                world
                    .get_component::<AudioListener2D>(entity)
                    .unwrap()
                    .zone_layers
                    .value(),
                0b0101
            );
        });
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

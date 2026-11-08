//! Listener volume, including the deferred read-through path.

use acacia_audio::AudioListener3D;
use acacia_audio::ffi::{acacia_audio_listener3d_get_volume, acacia_audio_listener3d_set_volume};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};

use super::support::{audio_world, reset_dispatch_state};

#[test]
fn listener_get_volume_returns_value() {
    let (mut world, _rx) = audio_world();
    world.register_component::<AudioListener3D>("AudioListener3D");
    enter_world(&mut world, |_| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        with_world_mut(|w| {
            let e = acacia_core::Entity::from(entity);
            w.add_component(e, AudioListener3D { volume: 0.6 });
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
        scope.with_mut(|world| world.add_component(e, AudioListener3D { volume: 0.25 }));

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            acacia_audio_listener3d_set_volume(entity, 0.75),
            StatusCode::Ok
        );
        assert!((acacia_audio_listener3d_get_volume(entity) - 0.75).abs() < f32::EPSILON);
        scope.with_mut(|world| {
            assert!(
                (world.get_component::<AudioListener3D>(e).unwrap().volume - 0.25).abs()
                    < f32::EPSILON
            );
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            assert!(
                (world.get_component::<AudioListener3D>(e).unwrap().volume - 0.75).abs()
                    < f32::EPSILON
            );
        });

        reset_dispatch_state();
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

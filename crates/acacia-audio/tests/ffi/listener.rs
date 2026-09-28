//! Listener volume, including the deferred read-through path.

use acacia_audio::ffi::{acacia_audio_listener3d_get_volume, acacia_audio_listener3d_set_volume};
use acacia_audio::AudioListener3D;
use acacia_ecs::world::World;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_world_commands,
};
use acacia_scripting_core::StatusCode;

use super::support::{audio_world, reset_dispatch_state};

#[test]
fn listener_get_volume_returns_value() {
    let (mut world, _rx) = audio_world();
    world.register_enableable_component::<AudioListener3D>("AudioListener3D");
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
    with_world_mut(|w| {
        let e = acacia_core::Entity::from(entity);
        w.add_component(e, AudioListener3D { volume: 0.6 });
    });

    assert!((acacia_audio_listener3d_get_volume(entity) - 0.6).abs() < f32::EPSILON);
    clear_world_ptr();
}

#[test]
fn listener_get_volume_no_component_returns_nan() {
    let (mut world, _rx) = audio_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
    assert!(acacia_audio_listener3d_get_volume(entity).is_nan());
    clear_world_ptr();
}

#[test]
fn listener_set_volume_updates_component() {
    let (mut world, _rx) = audio_world();
    world.register_enableable_component::<AudioListener3D>("AudioListener3D");
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
    with_world_mut(|w| {
        let e = acacia_core::Entity::from(entity);
        w.add_component(e, AudioListener3D::default());
    });

    let status = acacia_audio_listener3d_set_volume(entity, 0.3);
    assert_eq!(status, StatusCode::Ok);
    assert!((acacia_audio_listener3d_get_volume(entity) - 0.3).abs() < f32::EPSILON);
    clear_world_ptr();
}

#[test]
fn deferred_listener_volume_reads_through_and_flushes() {
    reset_dispatch_state();
    let (mut world, _rx) = audio_world();
    world.register_enableable_component::<AudioListener3D>("AudioListener3D");
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
    let e = acacia_core::Entity::from(entity);
    world.add_component(e, AudioListener3D { volume: 0.25 });

    enter_deferred();
    begin_script_overlay();

    assert_eq!(
        acacia_audio_listener3d_set_volume(entity, 0.75),
        StatusCode::Ok
    );
    assert!((acacia_audio_listener3d_get_volume(entity) - 0.75).abs() < f32::EPSILON);
    assert!(
        (world.get_component::<AudioListener3D>(e).unwrap().volume - 0.25).abs() < f32::EPSILON
    );

    end_script_overlay();
    exit_deferred();
    flush_world_commands(&mut world);

    assert!(
        (world.get_component::<AudioListener3D>(e).unwrap().volume - 0.75).abs() < f32::EPSILON
    );

    reset_dispatch_state();
    clear_world_ptr();
}

#[test]
fn listener_set_volume_no_component_returns_not_found() {
    let (mut world, _rx) = audio_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
    let status = acacia_audio_listener3d_set_volume(entity, 0.5);
    assert_eq!(status, StatusCode::ComponentNotFound);
    clear_world_ptr();
}

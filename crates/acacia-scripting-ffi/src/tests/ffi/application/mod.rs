use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

use super::*;

#[test]
fn quit_requests_first_exit_code() {
    let mut world = World::new();
    world.insert_resource(AppExit::default());
    set_world_ptr(&mut world as *mut World);

    assert_eq!(acacia_application_quit(23), StatusCode::Ok);
    assert_eq!(acacia_application_quit(-17), StatusCode::Ok);
    assert_eq!(world.resource::<AppExit>().exit_code(), Some(23));

    clear_world_ptr();
}

#[test]
fn quit_without_world_returns_internal_error() {
    clear_world_ptr();

    assert_eq!(acacia_application_quit(0), StatusCode::InternalError);
}

#[test]
fn quit_without_exit_resource_returns_internal_error() {
    let mut world = World::new();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(acacia_application_quit(0), StatusCode::InternalError);

    clear_world_ptr();
}

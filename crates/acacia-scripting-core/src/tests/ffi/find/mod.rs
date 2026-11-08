use acacia_ecs::world::World;

use super::*;
use crate::ffi::entity::acacia_entity_create;
use crate::ffi::name::acacia_entity_set_name;
use crate::ffi::world_ptr::enter_world;

fn setup() -> World {
    let mut world = World::new();
    world.register_component::<acacia_ecs::tags::Name>("Name");
    world
}

#[test]
fn find_by_name_success() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let name = b"Player";
        unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };

        let found = unsafe { acacia_find_entity_by_name(name.as_ptr(), name.len() as i32) };
        assert_eq!(found, entity);
    })
    .expect("no world is bound");
}

#[test]
fn find_by_name_no_match_returns_zero() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let _entity = acacia_entity_create();
        let name = b"Ghost";
        let found = unsafe { acacia_find_entity_by_name(name.as_ptr(), name.len() as i32) };
        assert_eq!(found, FfiEntity(0));
    })
    .expect("no world is bound");
}

#[test]
fn find_by_name_null_returns_zero() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let found = unsafe { acacia_find_entity_by_name(std::ptr::null(), 0) };
        assert_eq!(found, FfiEntity(0));
    })
    .expect("no world is bound");
}

#[test]
fn find_by_name_no_world_returns_zero() {
    let name = b"anything";
    let found = unsafe { acacia_find_entity_by_name(name.as_ptr(), name.len() as i32) };
    assert_eq!(found, FfiEntity(0));
}

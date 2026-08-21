use acacia_ecs::world::World;

use super::*;
use crate::ffi::entity::acacia_entity_create;
use crate::ffi::name::acacia_entity_set_name;
use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr, with_world_mut};

fn setup() -> World {
    clear_world_ptr();
    let mut world = World::new();
    world.register_component::<acacia_ecs::tags::Name>("Name");
    world.register_component::<acacia_ecs::tags::GameTag>("GameTag");
    world
}

#[test]
fn find_by_name_success() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let name = b"Player";
    unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };

    let found = unsafe { acacia_find_entity_by_name(name.as_ptr(), name.len() as i32) };
    assert_eq!(found, entity);

    clear_world_ptr();
}

#[test]
fn find_by_name_no_match_returns_zero() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let _entity = acacia_entity_create();
    let name = b"Ghost";
    let found = unsafe { acacia_find_entity_by_name(name.as_ptr(), name.len() as i32) };
    assert_eq!(found, FfiEntity(0));

    clear_world_ptr();
}

#[test]
fn find_by_name_null_returns_zero() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let found = unsafe { acacia_find_entity_by_name(std::ptr::null(), 0) };
    assert_eq!(found, FfiEntity(0));

    clear_world_ptr();
}

#[test]
fn find_by_name_no_world_returns_zero() {
    clear_world_ptr();
    let name = b"anything";
    let found = unsafe { acacia_find_entity_by_name(name.as_ptr(), name.len() as i32) };
    assert_eq!(found, FfiEntity(0));
}

#[test]
fn find_by_tag_success() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let e1 = acacia_entity_create();
    let e2 = acacia_entity_create();
    let _e3 = acacia_entity_create();

    with_world_mut(|w| {
        let ent1 = acacia_core::Entity::from(e1);
        let ent2 = acacia_core::Entity::from(e2);
        w.insert(ent1, acacia_ecs::tags::GameTag::new("Enemy"));
        w.insert(ent2, acacia_ecs::tags::GameTag::new("Enemy"));
    });

    let tag = b"Enemy";
    let mut buf = [FfiEntity(0); 8];
    let count = unsafe {
        acacia_find_entities_by_tag(
            tag.as_ptr(),
            tag.len() as i32,
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    assert_eq!(count, 2);
    assert!(buf[..2].contains(&e1));
    assert!(buf[..2].contains(&e2));

    clear_world_ptr();
}

#[test]
fn find_by_tag_no_match_returns_zero() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let _entity = acacia_entity_create();
    let tag = b"Nonexistent";
    let count = unsafe {
        acacia_find_entities_by_tag(tag.as_ptr(), tag.len() as i32, std::ptr::null_mut(), 0)
    };
    assert_eq!(count, 0);

    clear_world_ptr();
}

#[test]
fn find_by_tag_null_buffer_counts_only() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let e1 = acacia_entity_create();
    with_world_mut(|w| {
        let ent = acacia_core::Entity::from(e1);
        w.insert(ent, acacia_ecs::tags::GameTag::new("Ally"));
    });

    let tag = b"Ally";
    let count = unsafe {
        acacia_find_entities_by_tag(tag.as_ptr(), tag.len() as i32, std::ptr::null_mut(), 0)
    };
    assert_eq!(count, 1);

    clear_world_ptr();
}

#[test]
fn find_by_tag_buffer_too_small_returns_total_count() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let e1 = acacia_entity_create();
    let e2 = acacia_entity_create();
    let e3 = acacia_entity_create();
    with_world_mut(|w| {
        w.insert(
            acacia_core::Entity::from(e1),
            acacia_ecs::tags::GameTag::new("T"),
        );
        w.insert(
            acacia_core::Entity::from(e2),
            acacia_ecs::tags::GameTag::new("T"),
        );
        w.insert(
            acacia_core::Entity::from(e3),
            acacia_ecs::tags::GameTag::new("T"),
        );
    });

    let tag = b"T";
    let mut buf = [FfiEntity(0); 1];
    let count = unsafe {
        acacia_find_entities_by_tag(
            tag.as_ptr(),
            tag.len() as i32,
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    assert_eq!(count, 3);
    assert_ne!(buf[0], FfiEntity(0));

    clear_world_ptr();
}

#[test]
fn find_by_tag_null_tag_returns_zero() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let count =
        unsafe { acacia_find_entities_by_tag(std::ptr::null(), 0, std::ptr::null_mut(), 0) };
    assert_eq!(count, 0);

    clear_world_ptr();
}

#[test]
fn find_by_tag_no_world_returns_zero() {
    clear_world_ptr();
    let tag = b"anything";
    let count = unsafe {
        acacia_find_entities_by_tag(tag.as_ptr(), tag.len() as i32, std::ptr::null_mut(), 0)
    };
    assert_eq!(count, 0);
}

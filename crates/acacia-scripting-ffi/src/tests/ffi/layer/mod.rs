use super::*;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

#[test]
fn default_layer_name_round_trip() {
    let mut world = World::new();
    world.insert_resource(LayerNames::default());
    set_world_ptr(&mut world as *mut World);

    let name = b"Default";
    let layer = unsafe { acacia_layer_get_by_name(name.as_ptr(), name.len() as i32) };
    assert_eq!(layer, 0);

    let mut buf = [0u8; 16];
    let len = unsafe { acacia_layer_get_name(0, buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(len, 7);
    assert_eq!(&buf[..len as usize], b"Default");

    clear_world_ptr();
}

#[test]
fn custom_layer_name_round_trip() {
    let mut world = World::new();
    let mut names = LayerNames::default();
    names.set(5, "Gameplay");
    world.insert_resource(names);
    set_world_ptr(&mut world as *mut World);

    let name = b"Gameplay";
    let layer = unsafe { acacia_layer_get_by_name(name.as_ptr(), name.len() as i32) };
    assert_eq!(layer, 5);

    clear_world_ptr();
}

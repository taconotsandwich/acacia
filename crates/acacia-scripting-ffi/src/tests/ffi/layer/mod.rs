use super::*;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use std::mem::MaybeUninit;

/// Resolve `name` through the export; the outputs keep their values when it fails.
fn preset(name: &[u8], membership: &mut u32, mask: &mut u32) -> StatusCode {
    let mut membership_slot = MaybeUninit::new(*membership);
    let mut mask_slot = MaybeUninit::new(*mask);
    // SAFETY: `name` is `name.len()` readable bytes.
    let status = unsafe {
        acacia_collision_preset_get(
            name.as_ptr(),
            name.len() as i32,
            Some(&mut membership_slot),
            Some(&mut mask_slot),
        )
    };
    // SAFETY: both slots start initialized and the export only writes whole u32s.
    unsafe {
        *membership = membership_slot.assume_init();
        *mask = mask_slot.assume_init();
    }
    status
}

#[test]
fn default_layer_name_round_trip() {
    let mut world = World::new();
    world.insert_resource(RenderLayerNames::default());
    set_world_ptr(&mut world as *mut World);

    let name = b"Default";
    let layer = unsafe { acacia_layer_get_by_name(0, name.as_ptr(), name.len() as i32) };
    assert_eq!(layer, 0);

    let mut buf = [0u8; 16];
    let len = unsafe { acacia_layer_get_name(0, 0, buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(len, 7);
    assert_eq!(&buf[..len as usize], b"Default");

    clear_world_ptr();
}

#[test]
fn custom_layer_name_round_trip() {
    let mut world = World::new();
    let mut names = RenderLayerNames::default();
    names.set(5, "Gameplay");
    world.insert_resource(names);
    set_world_ptr(&mut world as *mut World);

    let name = b"Gameplay";
    let layer = unsafe { acacia_layer_get_by_name(0, name.as_ptr(), name.len() as i32) };
    assert_eq!(layer, 5);

    clear_world_ptr();
}

#[test]
fn namespaces_and_collision_presets_resolve_independently() {
    let mut world = World::new();
    world.insert_resource(RenderLayerNames::from_csv("Default,UI"));
    world.insert_resource(PhysicsLayerNames::from_csv("Default,Enemy"));
    let mut settings = acacia_app::CollisionSettings::default();
    settings.presets.insert(
        "Actor".into(),
        acacia_ecs::CollisionFilter {
            membership: 0x80000002,
            mask: 0x80000004,
        },
    );
    world.insert_resource(settings);
    set_world_ptr(&mut world);
    assert_eq!(unsafe { acacia_layer_get_by_name(0, b"UI".as_ptr(), 2) }, 1);
    assert_eq!(
        unsafe { acacia_layer_get_by_name(1, b"UI".as_ptr(), 2) },
        -1
    );
    assert_eq!(
        unsafe { acacia_layer_get_by_name(1, b"Enemy".as_ptr(), 5) },
        1
    );
    let (mut membership, mut mask) = (0, 0);
    assert_eq!(preset(b"Actor", &mut membership, &mut mask), StatusCode::Ok);
    assert_eq!((membership, mask), (0x80000002, 0x80000004));
    assert_eq!(
        preset(b"Unknown", &mut membership, &mut mask),
        StatusCode::InvalidArgument
    );
    assert_eq!((membership, mask), (0x80000002, 0x80000004));
    clear_world_ptr();
}

#[test]
fn zone_layers_resolve_as_their_own_namespace() {
    let mut world = World::new();
    world.insert_resource(RenderLayerNames::from_csv("Default,UI"));
    world.insert_resource(acacia_ecs::layers::ZoneLayerNames::from_csv(
        "Default,Water",
    ));
    set_world_ptr(&mut world);
    assert_eq!(
        unsafe { acacia_layer_get_by_name(2, b"Water".as_ptr(), 5) },
        1
    );
    assert_eq!(
        unsafe { acacia_layer_get_by_name(0, b"Water".as_ptr(), 5) },
        -1
    );
    assert_eq!(
        unsafe { acacia_layer_get_by_name(2, b"UI".as_ptr(), 2) },
        -1
    );

    let mut buf = [0u8; 16];
    let len = unsafe { acacia_layer_get_name(2, 1, buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(&buf[..len.max(0) as usize], b"Water");
    clear_world_ptr();
}

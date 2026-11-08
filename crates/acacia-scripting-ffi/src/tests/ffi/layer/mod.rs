use super::*;
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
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
    enter_world(&mut world, |_| {
        let name = b"Default";
        let layer = unsafe { acacia_layer_get_by_name(0, name.as_ptr(), name.len() as i32) };
        assert_eq!(layer, 0);

        let mut buf = [0u8; 16];
        let len = unsafe { acacia_layer_get_name(0, 0, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 7);
        assert_eq!(&buf[..len as usize], b"Default");
    })
    .expect("no world is bound");
}

#[test]
fn custom_layer_name_round_trip() {
    let mut world = World::new();
    let mut names = RenderLayerNames::default();
    names.set(5, "Gameplay");
    world.insert_resource(names);
    enter_world(&mut world, |_| {
        let name = b"Gameplay";
        let layer = unsafe { acacia_layer_get_by_name(0, name.as_ptr(), name.len() as i32) };
        assert_eq!(layer, 5);
    })
    .expect("no world is bound");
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
    enter_world(&mut world, |_| {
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
    })
    .expect("no world is bound");
}

#[test]
fn zone_layers_resolve_as_their_own_namespace() {
    let mut world = World::new();
    world.insert_resource(RenderLayerNames::from_csv("Default,UI"));
    world.insert_resource(acacia_ecs::layers::ZoneLayerNames::from_csv(
        "Default,Water",
    ));
    enter_world(&mut world, |_| {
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
    })
    .expect("no world is bound");
}

#[test]
fn layer_names_size_query_and_short_buffers_write_nothing() {
    let mut world = World::new();
    world.insert_resource(RenderLayerNames::default());
    enter_world(&mut world, |_| {
        let len = unsafe { acacia_layer_get_name(0, 0, std::ptr::null_mut(), 16) };
        assert_eq!(len, -7);
        let mut buf = [0u8; 4];
        let len = unsafe { acacia_layer_get_name(0, 0, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, -7);
        assert_eq!(buf, [0; 4]);
    })
    .expect("no world is bound");
}

#[test]
fn layer_name_negative_length_names_the_buffer() {
    let mut buf = [0u8; 4];
    let len = unsafe { acacia_layer_get_name(0, 0, buf.as_mut_ptr(), -1) };
    assert_eq!(len, 0);
    assert_eq!(peek_last_error(), "out_buf: negative length -1");
    assert_eq!(buf, [0; 4]);
}

#[test]
fn layer_lookup_rejects_bad_names_by_pointer() {
    let layer = unsafe { acacia_layer_get_by_name(0, std::ptr::null(), 3) };
    assert_eq!(layer, -1);
    assert_eq!(peek_last_error(), "name_ptr: null pointer with length 3");
    let layer = unsafe { acacia_layer_get_by_name(0, b"UI".as_ptr(), -1) };
    assert_eq!(layer, -1);
    assert_eq!(peek_last_error(), "name_ptr: negative length -1");
    let bad = [0xFF];
    let layer = unsafe { acacia_layer_get_by_name(0, bad.as_ptr(), 1) };
    assert_eq!(layer, -1);
    assert_eq!(peek_last_error(), "name_ptr: invalid UTF-8 at byte 0");
}

#[test]
fn collision_preset_names_its_bad_arguments() {
    let mut world = World::new();
    world.insert_resource(acacia_app::CollisionSettings::default());
    enter_world(&mut world, |_| {
        let (mut membership, mut mask) = (MaybeUninit::new(0), MaybeUninit::new(0));
        // SAFETY: a null pointer with length 0 is the empty name.
        let status = unsafe {
            acacia_collision_preset_get(std::ptr::null(), 0, Some(&mut membership), Some(&mut mask))
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "unknown collision preset");
        // SAFETY: the export checks the pointer before reading it.
        let status = unsafe {
            acacia_collision_preset_get(std::ptr::null(), 4, Some(&mut membership), Some(&mut mask))
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "ptr: null pointer with length 4");
        // SAFETY: the name is 5 readable bytes.
        let status =
            unsafe { acacia_collision_preset_get(b"Actor".as_ptr(), 5, None, Some(&mut mask)) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "membership: null pointer");
    })
    .expect("no world is bound");
}

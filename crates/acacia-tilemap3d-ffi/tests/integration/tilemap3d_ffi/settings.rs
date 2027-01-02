//! The tilemap-wide settings over FFI, and the cell, local and world
//! coordinates the cell size and the global transform drive.

use acacia_core::Vector3;
use acacia_core::engine::ToGlam;
use acacia_tilemap3d_ffi::{
    acacia_tilemap3d_get_cell_size, acacia_tilemap3d_get_receive_shadows, acacia_tilemap3d_get_shadow_casting_mode,
    acacia_tilemap3d_get_tile_anchor, acacia_tilemap3d_local_to_tile, acacia_tilemap3d_set_receive_shadows,
    acacia_tilemap3d_set_shadow_casting_mode, acacia_tilemap3d_set_tile_anchor, acacia_tilemap3d_tile_to_local,
    acacia_tilemap3d_tile_to_world, acacia_tilemap3d_world_to_tile,
};

use acacia_ffi_abi::Out;

use super::*;

#[test]
fn ffi_settings_round_trip_and_reject_invalid_values() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = spawn_tilemap(loaded_tileset(), &[]);
        let read = |get: extern "C" fn(FfiEntity, Out<'_, FfiVec3>) -> StatusCode| {
            let mut out = Slot::new(ffi(Vector3::splat(f32::NAN)));
            assert_eq!(get(entity, out.out()), StatusCode::Ok);
            vec3(out.get())
        };
        let shadow_mode = || {
            let mut out = Slot::new(u8::MAX);
            assert_eq!(
                acacia_tilemap3d_get_shadow_casting_mode(entity, out.out()),
                StatusCode::Ok
            );
            out.get()
        };
        let receive_shadows = || {
            let mut out = Slot::new(u8::MAX);
            assert_eq!(acacia_tilemap3d_get_receive_shadows(entity, out.out()), StatusCode::Ok);
            out.get()
        };

        assert_eq!(read(acacia_tilemap3d_get_cell_size), Vector3::ONE);
        assert_eq!(read(acacia_tilemap3d_get_tile_anchor), Vector3::splat(0.5));
        assert_eq!(shadow_mode(), 0);
        assert_eq!(receive_shadows(), 1);

        let size = Vector3::new(2.0, 1.0, 0.5);
        assert_eq!(acacia_tilemap3d_set_cell_size(entity, ffi(size)), StatusCode::Ok);
        assert_eq!(read(acacia_tilemap3d_get_cell_size), size);
        scope.with_mut(|world| assert_eq!(live(world, entity, Tilemap3D::cell_size), size));
        for bad in [
            Vector3::new(1.0, 0.0, 1.0),
            Vector3::new(-1.0, 1.0, 1.0),
            Vector3::new(1.0, f32::NAN, 1.0),
            Vector3::new(1.0, 1.0, f32::INFINITY),
        ] {
            assert_eq!(
                acacia_tilemap3d_set_cell_size(entity, ffi(bad)),
                StatusCode::InvalidArgument,
                "{bad}"
            );
        }
        assert_eq!(read(acacia_tilemap3d_get_cell_size), size);

        assert_eq!(
            acacia_tilemap3d_set_tile_anchor(entity, ffi(Vector3::new(0.0, -1.0, 2.0))),
            StatusCode::Ok
        );
        assert_eq!(read(acacia_tilemap3d_get_tile_anchor), Vector3::new(0.0, -1.0, 2.0));
        assert_eq!(
            acacia_tilemap3d_set_tile_anchor(entity, ffi(Vector3::splat(f32::NEG_INFINITY))),
            StatusCode::InvalidArgument
        );

        for (code, expected) in [
            (0u8, acacia_core::ShadowCastingMode::On),
            (1, acacia_core::ShadowCastingMode::Off),
            (2, acacia_core::ShadowCastingMode::TwoSided),
            (3, acacia_core::ShadowCastingMode::ShadowsOnly),
        ] {
            assert_eq!(acacia_tilemap3d_set_shadow_casting_mode(entity, code), StatusCode::Ok);
            assert_eq!(shadow_mode(), code);
            scope.with_mut(|world| assert_eq!(live(world, entity, Tilemap3D::shadow_casting_mode), expected));
        }
        assert_eq!(
            acacia_tilemap3d_set_shadow_casting_mode(entity, 4),
            StatusCode::InvalidArgument
        );
        assert_eq!(shadow_mode(), 3);

        assert_eq!(acacia_tilemap3d_set_receive_shadows(entity, 0), StatusCode::Ok);
        assert_eq!(receive_shadows(), 0);
        scope.with_mut(|world| assert!(!live(world, entity, Tilemap3D::receive_shadows)));
        assert_eq!(acacia_tilemap3d_set_receive_shadows(entity, 7), StatusCode::Ok);
        assert_eq!(receive_shadows(), 1);
        scope.with_mut(|world| assert!(live(world, entity, Tilemap3D::receive_shadows)));

        assert_eq!(
            acacia_tilemap3d_get_cell_size(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_cell_size: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn ffi_coordinates_follow_the_cell_size_and_global_transform() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = spawn_tilemap(loaded_tileset(), &[]);
        let transform = acacia_ecs::engine::world_transform_3d(
            Vector3::new(10.0, 0.0, -4.0).to_glam(),
            acacia_core::Quaternion::IDENTITY.to_glam(),
            Vector3::ONE.to_glam(),
        );
        add_transform(entity, transform);
        assert_eq!(
            acacia_tilemap3d_set_cell_size(entity, ffi(Vector3::new(2.0, 1.0, 1.0))),
            StatusCode::Ok
        );

        let mut out = Slot::new(ffi(Vector3::splat(f32::NAN)));
        assert_eq!(
            acacia_tilemap3d_tile_to_local(entity, 1, 2, 3, out.out()),
            StatusCode::Ok
        );
        assert_eq!(vec3(out.get()), Vector3::new(3.0, 2.5, 3.5));
        assert_eq!(
            acacia_tilemap3d_tile_to_world(entity, 1, 2, 3, out.out()),
            StatusCode::Ok
        );
        assert_eq!(vec3(out.get()), Vector3::new(13.0, 2.5, -0.5));

        let mut cell = Slot::new([i32::MIN; 3]);
        for expected in [Vector3Int::ZERO, Vector3Int::new(1, 2, 3), Vector3Int::new(-4, 7, -1)] {
            assert_eq!(
                acacia_tilemap3d_tile_to_world(entity, expected.x, expected.y, expected.z, out.out()),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_tilemap3d_world_to_tile(entity, out.get(), cell.out()),
                StatusCode::Ok
            );
            assert_eq!(Vector3Int::from_array(cell.get()), expected);
        }
        assert_eq!(
            acacia_tilemap3d_local_to_tile(entity, ffi(Vector3::new(-0.5, 0.0, 1.9)), cell.out()),
            StatusCode::Ok
        );
        assert_eq!(Vector3Int::from_array(cell.get()), Vector3Int::new(-1, 0, 1));

        assert_eq!(
            acacia_tilemap3d_world_to_tile(entity, ffi(Vector3::splat(f32::NAN)), cell.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap3d_local_to_tile(entity, ffi(Vector3::splat(f32::INFINITY)), cell.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap3d_local_to_tile(entity, ffi(Vector3::ZERO), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_cell: null pointer");

        // A zero scale has no inverse, so no world point names a cell.
        with_world_mut(|w| {
            let mut global = w
                .get_component_mut::<WorldTransform3D>(acacia_core::Entity::from(entity))
                .expect("transform present");
            *global = acacia_ecs::engine::world_transform_3d(
                global.position().to_glam(),
                global.rotation().to_glam(),
                Vector3::new(1.0, 0.0, 1.0).to_glam(),
            );
        });
        assert_eq!(
            acacia_tilemap3d_world_to_tile(entity, ffi(Vector3::ZERO), cell.out()),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn ffi_world_coordinates_need_a_global_transform() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = spawn_tilemap(loaded_tileset(), &[]);
        let mut cell = Slot::new([0i32; 3]);
        let mut out = Slot::new(ffi(Vector3::ZERO));
        assert_eq!(
            acacia_tilemap3d_world_to_tile(entity, ffi(Vector3::ZERO), cell.out()),
            StatusCode::MissingRequiredComponent
        );
        assert_eq!(
            acacia_tilemap3d_tile_to_world(entity, 0, 0, 0, out.out()),
            StatusCode::MissingRequiredComponent
        );
        // Local space needs none.
        assert_eq!(
            acacia_tilemap3d_tile_to_local(entity, 0, 0, 0, out.out()),
            StatusCode::Ok
        );
        assert_eq!(vec3(out.get()), Vector3::splat(0.5));
    })
    .expect("no world is bound");
}

/// A tilemap whose parent moved since propagation converts cells from where
/// the parent is now.
#[test]
fn ffi_world_coordinates_follow_a_parent_moved_since_propagation() {
    use acacia_ecs::{Children, Parent, Transform3D};

    let mut world = setup_world();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    let at = |x, y| Transform3D::identity().with_local_position(Vector3::new(x, y, 0.0));
    enter_world(&mut world, |_| {
        let entity = spawn_tilemap(loaded_tileset(), &[]);
        with_world_mut(|w| {
            let parent = w.spawn();
            w.add_component(parent, at(1.0, 0.0));
            w.add_component(entity.into(), at(0.0, 2.0));
            w.set_parent(entity.into(), parent);
            w.propagate_transforms_3d();
            *w.get_component_mut::<Transform3D>(parent).expect("transform present") = at(8.0, 0.0);
        });

        let mut out = Slot::new(ffi(Vector3::ZERO));
        assert_eq!(
            acacia_tilemap3d_tile_to_world(entity, 0, 0, 0, out.out()),
            StatusCode::Ok
        );
        assert_eq!(vec3(out.get()), Vector3::new(8.5, 2.5, 0.5));
        let mut cell = Slot::new([i32::MIN; 3]);
        assert_eq!(
            acacia_tilemap3d_world_to_tile(entity, ffi(Vector3::new(9.5, 4.5, 3.5)), cell.out()),
            StatusCode::Ok
        );
        assert_eq!(cell.get(), [1, 2, 3]);
    })
    .expect("no world is bound");
}

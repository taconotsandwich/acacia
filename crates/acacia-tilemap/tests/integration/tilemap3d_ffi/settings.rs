//! The tilemap-wide settings over FFI, and the cell, local and world
//! coordinates the cell size and the global transform drive.

use acacia_tilemap::tilemap3d::ffi::{
    acacia_tilemap3d_get_cast_shadows, acacia_tilemap3d_get_cell_size,
    acacia_tilemap3d_get_tile_anchor, acacia_tilemap3d_local_to_tile,
    acacia_tilemap3d_set_tile_anchor, acacia_tilemap3d_tile_to_local,
    acacia_tilemap3d_tile_to_world, acacia_tilemap3d_world_to_tile,
};

use super::*;

#[test]
fn ffi_settings_round_trip_and_reject_invalid_values() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = spawn_tilemap(loaded_tileset(), &[]);
        let read = |get: unsafe extern "C" fn(FfiEntity, *mut FfiVec3) -> StatusCode| {
            let mut out = ffi(Vec3::NAN);
            assert_eq!(unsafe { get(entity, &mut out) }, StatusCode::Ok);
            vec3(out)
        };
        let shadows = || {
            let mut out = u8::MAX;
            assert_eq!(
                unsafe { acacia_tilemap3d_get_cast_shadows(entity, &mut out) },
                StatusCode::Ok
            );
            out
        };

        assert_eq!(read(acacia_tilemap3d_get_cell_size), Vec3::ONE);
        assert_eq!(read(acacia_tilemap3d_get_tile_anchor), Vec3::splat(0.5));
        assert_eq!(shadows(), 1);

        let size = Vec3::new(2.0, 1.0, 0.5);
        assert_eq!(
            acacia_tilemap3d_set_cell_size(entity, ffi(size)),
            StatusCode::Ok
        );
        assert_eq!(read(acacia_tilemap3d_get_cell_size), size);
        scope.with_mut(|world| assert_eq!(live(world, entity, Tilemap3D::cell_size), size));
        for bad in [
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::new(-1.0, 1.0, 1.0),
            Vec3::new(1.0, f32::NAN, 1.0),
            Vec3::new(1.0, 1.0, f32::INFINITY),
        ] {
            assert_eq!(
                acacia_tilemap3d_set_cell_size(entity, ffi(bad)),
                StatusCode::InvalidArgument,
                "{bad}"
            );
        }
        assert_eq!(read(acacia_tilemap3d_get_cell_size), size);

        assert_eq!(
            acacia_tilemap3d_set_tile_anchor(entity, ffi(Vec3::new(0.0, -1.0, 2.0))),
            StatusCode::Ok
        );
        assert_eq!(
            read(acacia_tilemap3d_get_tile_anchor),
            Vec3::new(0.0, -1.0, 2.0)
        );
        assert_eq!(
            acacia_tilemap3d_set_tile_anchor(entity, ffi(Vec3::splat(f32::NEG_INFINITY))),
            StatusCode::InvalidArgument
        );

        assert_eq!(acacia_tilemap3d_set_cast_shadows(entity, 0), StatusCode::Ok);
        assert_eq!(shadows(), 0);
        assert_eq!(acacia_tilemap3d_set_cast_shadows(entity, 7), StatusCode::Ok);
        assert_eq!(shadows(), 1);
        scope.with_mut(|world| assert!(live(world, entity, Tilemap3D::cast_shadows)));

        assert_eq!(
            unsafe { acacia_tilemap3d_get_cell_size(entity, std::ptr::null_mut()) },
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn ffi_coordinates_follow_the_cell_size_and_global_transform() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = spawn_tilemap(loaded_tileset(), &[]);
        let mut transform = GlobalTransform3D::identity();
        transform.position = Vec3::new(10.0, 0.0, -4.0);
        add_transform(entity, transform);
        assert_eq!(
            acacia_tilemap3d_set_cell_size(entity, ffi(Vec3::new(2.0, 1.0, 1.0))),
            StatusCode::Ok
        );

        let mut out = ffi(Vec3::NAN);
        assert_eq!(
            unsafe { acacia_tilemap3d_tile_to_local(entity, 1, 2, 3, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(vec3(out), Vec3::new(3.0, 2.5, 3.5));
        assert_eq!(
            unsafe { acacia_tilemap3d_tile_to_world(entity, 1, 2, 3, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(vec3(out), Vec3::new(13.0, 2.5, -0.5));

        let mut cell = [i32::MIN; 3];
        for expected in [IVec3::ZERO, IVec3::new(1, 2, 3), IVec3::new(-4, 7, -1)] {
            assert_eq!(
                unsafe {
                    acacia_tilemap3d_tile_to_world(
                        entity, expected.x, expected.y, expected.z, &mut out,
                    )
                },
                StatusCode::Ok
            );
            assert_eq!(
                unsafe { acacia_tilemap3d_world_to_tile(entity, out, cell.as_mut_ptr()) },
                StatusCode::Ok
            );
            assert_eq!(IVec3::from_array(cell), expected);
        }
        assert_eq!(
            unsafe {
                acacia_tilemap3d_local_to_tile(
                    entity,
                    ffi(Vec3::new(-0.5, 0.0, 1.9)),
                    cell.as_mut_ptr(),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(IVec3::from_array(cell), IVec3::new(-1, 0, 1));

        assert_eq!(
            unsafe { acacia_tilemap3d_world_to_tile(entity, ffi(Vec3::NAN), cell.as_mut_ptr()) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_tilemap3d_local_to_tile(
                    entity,
                    ffi(Vec3::splat(f32::INFINITY)),
                    cell.as_mut_ptr(),
                )
            },
            StatusCode::InvalidArgument
        );

        // A zero scale has no inverse, so no world point names a cell.
        with_world_mut(|w| {
            w.get_component_mut::<GlobalTransform3D>(acacia_core::Entity::from(entity))
                .expect("transform present")
                .scale = Vec3::new(1.0, 0.0, 1.0);
        });
        assert_eq!(
            unsafe { acacia_tilemap3d_world_to_tile(entity, ffi(Vec3::ZERO), cell.as_mut_ptr()) },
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
        let mut cell = [0i32; 3];
        let mut out = ffi(Vec3::ZERO);
        assert_eq!(
            unsafe { acacia_tilemap3d_world_to_tile(entity, ffi(Vec3::ZERO), cell.as_mut_ptr()) },
            StatusCode::MissingRequiredComponent
        );
        assert_eq!(
            unsafe { acacia_tilemap3d_tile_to_world(entity, 0, 0, 0, &mut out) },
            StatusCode::MissingRequiredComponent
        );
        // Local space needs none.
        assert_eq!(
            unsafe { acacia_tilemap3d_tile_to_local(entity, 0, 0, 0, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(vec3(out), Vec3::splat(0.5));
    })
    .expect("no world is bound");
}

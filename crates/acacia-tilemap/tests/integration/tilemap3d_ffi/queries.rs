//! Raycasts through the cells, and the collision and property queries off
//! the tilemap's loaded tileset.

use acacia_tilemap::tilemap3d::ffi::{
    acacia_tilemap3d_cell_has_collision, acacia_tilemap3d_raycast,
    acacia_tilemap3d_tile_has_collision, acacia_tilemap3d_tile_property_bool,
    acacia_tilemap3d_tile_property_f64, acacia_tilemap3d_tile_property_i64,
    acacia_tilemap3d_tile_property_string,
};

use super::*;

/// The outputs of one raycast: the cell, normal, distance, tile id and
/// orientation of the hit, or `None` for a miss.
type Hit = Option<(IVec3, IVec3, f32, i32, u8)>;

fn raycast(entity: FfiEntity, origin: Vec3, direction: Vec3, max_distance: f32) -> Hit {
    let (mut cell, mut normal) = ([i32::MIN; 3], [i32::MIN; 3]);
    let (mut distance, mut tile, mut turn, mut found) = (f32::NAN, i32::MIN, u8::MAX, u8::MAX);
    let status = unsafe {
        acacia_tilemap3d_raycast(
            entity,
            ffi(origin),
            ffi(direction),
            max_distance,
            cell.as_mut_ptr(),
            normal.as_mut_ptr(),
            &mut distance,
            &mut tile,
            &mut turn,
            &mut found,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    match found {
        0 => None,
        1 => Some((
            IVec3::from_array(cell),
            IVec3::from_array(normal),
            distance,
            tile,
            turn,
        )),
        other => panic!("found is {other}"),
    }
}

fn raycast_status(
    entity: FfiEntity,
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
) -> StatusCode {
    let (mut cell, mut normal) = ([0i32; 3], [0i32; 3]);
    let (mut distance, mut tile, mut turn, mut found) = (0f32, 0i32, 0u8, 0u8);
    unsafe {
        acacia_tilemap3d_raycast(
            entity,
            ffi(origin),
            ffi(direction),
            max_distance,
            cell.as_mut_ptr(),
            normal.as_mut_ptr(),
            &mut distance,
            &mut tile,
            &mut turn,
            &mut found,
        )
    }
}

#[test]
fn ffi_raycast_finds_the_first_tile_in_world_space() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = spawn_tilemap(
            loaded_tileset(),
            &[
                (IVec3::new(5, 0, 0), TileCell3D::new(1, orientation(13))),
                (
                    IVec3::new(8, 0, 0),
                    TileCell3D::new(0, CellOrientation::IDENTITY),
                ),
            ],
        );
        let mut transform = GlobalTransform3D::identity();
        transform.position = Vec3::new(1.0, 0.0, 0.0);
        add_transform(entity, transform);

        let origin = Vec3::new(1.5, 0.5, 0.5);
        let (cell, normal, distance, tile, turn) =
            raycast(entity, origin, Vec3::X, 10.0).expect("the ray reaches cell (5, 0, 0)");
        assert_eq!(
            (cell, normal, tile, turn),
            (IVec3::new(5, 0, 0), IVec3::NEG_X, 1, 13)
        );
        assert!((distance - 4.5).abs() < 1e-4, "{distance}");

        assert_eq!(raycast(entity, origin, Vec3::X, 4.4), None);
        assert!(raycast(entity, origin, Vec3::X, f32::INFINITY).is_some());
        assert_eq!(raycast(entity, origin, Vec3::NEG_X, 100.0), None);
        assert_eq!(raycast(entity, origin, Vec3::ZERO, 10.0), None);

        // Distances are world units: twice the scale, twice as far.
        with_world_mut(|w| {
            w.get_component_mut::<GlobalTransform3D>(acacia_core::Entity::from(entity))
                .expect("transform present")
                .scale = Vec3::splat(2.0);
        });
        let (cell, _, distance, _, _) =
            raycast(entity, Vec3::new(2.0, 1.0, 1.0), Vec3::X, 20.0).expect("a hit");
        assert_eq!(cell, IVec3::new(5, 0, 0));
        assert!((distance - 9.0).abs() < 1e-4, "{distance}");

        assert_eq!(
            raycast_status(entity, Vec3::NAN, Vec3::X, 1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            raycast_status(entity, origin, Vec3::splat(f32::INFINITY), 1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            raycast_status(entity, origin, Vec3::X, -1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            raycast_status(entity, origin, Vec3::X, f32::NAN),
            StatusCode::InvalidArgument
        );

        let bare = spawn_tilemap(loaded_tileset(), &[]);
        assert_eq!(
            raycast_status(bare, origin, Vec3::X, 1.0),
            StatusCode::MissingRequiredComponent
        );
    })
    .expect("no world is bound");
}

#[test]
fn ffi_collision_queries_read_the_tileset_defs() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let solid = IVec3::new(0, 0, 0);
        let open = IVec3::new(1, 0, 0);
        let entity = spawn_tilemap(
            loaded_tileset(),
            &[
                (solid, TileCell3D::new(0, CellOrientation::IDENTITY)),
                (open, TileCell3D::new(1, CellOrientation::IDENTITY)),
            ],
        );

        let cell_has = |cell: IVec3| {
            let mut has = u8::MAX;
            assert_eq!(
                unsafe {
                    acacia_tilemap3d_cell_has_collision(entity, cell.x, cell.y, cell.z, &mut has)
                },
                StatusCode::Ok
            );
            has
        };
        assert_eq!(cell_has(solid), 1);
        assert_eq!(cell_has(open), 0);
        assert_eq!(cell_has(IVec3::new(0, 1, 0)), 0);
        assert_eq!(cell_has(IVec3::new(90, 0, 0)), 0);

        let mut has = u8::MAX;
        assert_eq!(
            unsafe { acacia_tilemap3d_tile_has_collision(entity, 0, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 1);
        assert_eq!(
            unsafe { acacia_tilemap3d_tile_has_collision(entity, 1, &mut has) },
            StatusCode::Ok
        );
        assert_eq!(has, 0);
        for bad in [2, -1] {
            assert_eq!(
                unsafe { acacia_tilemap3d_tile_has_collision(entity, bad, &mut has) },
                StatusCode::InvalidArgument
            );
        }

        // The pending write is what the calling script sees.
        enter_deferred();
        begin_script_overlay();
        assert_eq!(set_tile(entity, open, 0, 0), StatusCode::Ok);
        assert_eq!(cell_has(open), 1);
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);
        assert_eq!(cell_has(open), 1);

        let unloaded = spawn_tilemap(Handle::new(AssetId::new()), &[]);
        assert_eq!(
            unsafe { acacia_tilemap3d_cell_has_collision(unloaded, 0, 0, 0, &mut has) },
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

#[test]
fn ffi_tile_property_lookups_enforce_exact_types() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let mut def = tile_def(4, TileCollision3D::None);
        def.properties.insert("solid".into(), true.into());
        def.properties.insert("damage".into(), 7i64.into());
        def.properties.insert("speed".into(), 0.5f64.into());
        def.properties.insert("label".into(), "stone".into());
        let entity = spawn_tilemap(loaded_tileset_of(vec![def]), &[]);

        let bool_of = |tile: i32, key: &str| {
            let (mut value, mut found) = (u8::MAX, u8::MAX);
            let status = unsafe {
                acacia_tilemap3d_tile_property_bool(
                    entity,
                    tile,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut value,
                    &mut found,
                )
            };
            (status, found, value)
        };
        assert_eq!(bool_of(4, "solid"), (StatusCode::Ok, 1, 1));
        // A missing key and a type mismatch both report not found, still Ok.
        assert_eq!(bool_of(4, "absent").0, StatusCode::Ok);
        assert_eq!(bool_of(4, "absent").1, 0);
        assert_eq!(bool_of(4, "damage").1, 0);
        assert_eq!(bool_of(0, "solid").0, StatusCode::InvalidArgument);

        let (mut i, mut f, mut found) = (0i64, 0f64, u8::MAX);
        let key = "damage";
        assert_eq!(
            unsafe {
                acacia_tilemap3d_tile_property_i64(
                    entity,
                    4,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut i,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!((found, i), (1, 7));
        let key = "speed";
        assert_eq!(
            unsafe {
                acacia_tilemap3d_tile_property_f64(
                    entity,
                    4,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut f,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!((found, f), (1, 0.5));

        // The string lookup probes the length, then copies.
        let key = "label";
        let (mut len, mut buf) = (-1i32, [0u8; 8]);
        assert_eq!(
            unsafe {
                acacia_tilemap3d_tile_property_string(
                    entity,
                    4,
                    key.as_ptr(),
                    key.len() as i32,
                    std::ptr::null_mut(),
                    0,
                    &mut len,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!((found, len), (1, 5));
        assert_eq!(
            unsafe {
                acacia_tilemap3d_tile_property_string(
                    entity,
                    4,
                    key.as_ptr(),
                    key.len() as i32,
                    buf.as_mut_ptr(),
                    buf.len() as i32,
                    &mut len,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!(&buf[..len as usize], b"stone");

        let bad = [0xffu8, 0xfe];
        assert_eq!(
            unsafe {
                acacia_tilemap3d_tile_property_i64(entity, 4, bad.as_ptr(), 2, &mut i, &mut found)
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_tilemap3d_tile_property_i64(
                    entity,
                    4,
                    std::ptr::null(),
                    0,
                    &mut i,
                    &mut found,
                )
            },
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

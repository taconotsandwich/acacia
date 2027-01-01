//! Raycasts through the cells, and the collision and property queries off
//! the tilemap's loaded tileset.

use acacia_core::engine::ToGlam;
use acacia_tilemap3d_ffi::{
    acacia_tilemap3d_cell_has_collision, acacia_tilemap3d_raycast, acacia_tilemap3d_tile_has_collision,
    acacia_tilemap3d_tile_property_bool, acacia_tilemap3d_tile_property_f64, acacia_tilemap3d_tile_property_i64,
    acacia_tilemap3d_tile_property_string,
};

use acacia_scripting_ffi::test_support::property::{scalar, scalar_raw, string, string_raw};

use super::*;

/// The outputs of one raycast: the cell, normal, distance, tile id and
/// orientation of the hit, or `None` for a miss.
type Hit = Option<(Vector3Int, Vector3Int, f32, i32, u8)>;

fn raycast_result(
    entity: FfiEntity,
    origin: Vector3,
    direction: Vector3,
    max_distance: f32,
) -> Result<Hit, StatusCode> {
    let (mut cell, mut normal) = (Slot::new([i32::MIN; 3]), Slot::new([i32::MIN; 3]));
    let (mut distance, mut tile) = (Slot::new(f32::NAN), Slot::new(i32::MIN));
    let (mut turn, mut found) = (Slot::new(u8::MAX), Slot::new(u8::MAX));
    let status = acacia_tilemap3d_raycast(
        entity,
        ffi(origin),
        ffi(direction),
        max_distance,
        cell.out(),
        normal.out(),
        distance.out(),
        tile.out(),
        turn.out(),
        found.out(),
    );
    if status != StatusCode::Ok {
        return Err(status);
    }
    match found.get() {
        0 => Ok(None),
        1 => Ok(Some((
            Vector3Int::from_array(cell.get()),
            Vector3Int::from_array(normal.get()),
            distance.get(),
            tile.get(),
            turn.get(),
        ))),
        other => panic!("found is {other}"),
    }
}

fn raycast(entity: FfiEntity, origin: Vector3, direction: Vector3, max_distance: f32) -> Hit {
    raycast_result(entity, origin, direction, max_distance).expect("the raycast runs")
}

fn raycast_status(entity: FfiEntity, origin: Vector3, direction: Vector3, max_distance: f32) -> StatusCode {
    raycast_result(entity, origin, direction, max_distance)
        .err()
        .unwrap_or(StatusCode::Ok)
}

#[test]
fn ffi_raycast_finds_the_first_tile_in_world_space() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = spawn_tilemap(
            loaded_tileset(),
            &[
                (Vector3Int::new(5, 0, 0), TileCell3D::new(1, orientation(13))),
                (Vector3Int::new(8, 0, 0), TileCell3D::new(0, CellOrientation::IDENTITY)),
            ],
        );
        let transform = acacia_ecs::engine::world_transform_3d(
            Vector3::new(1.0, 0.0, 0.0).to_glam(),
            acacia_core::Quaternion::IDENTITY.to_glam(),
            Vector3::ONE.to_glam(),
        );
        add_transform(entity, transform);

        let origin = Vector3::new(1.5, 0.5, 0.5);
        let (cell, normal, distance, tile, turn) =
            raycast(entity, origin, Vector3::UNIT_X, 10.0).expect("the ray reaches cell (5, 0, 0)");
        assert_eq!(
            (cell, normal, tile, turn),
            (Vector3Int::new(5, 0, 0), -Vector3Int::RIGHT, 1, 13)
        );
        assert!((distance - 4.5).abs() < 1e-4, "{distance}");

        assert_eq!(raycast(entity, origin, Vector3::UNIT_X, 4.4), None);
        assert!(raycast(entity, origin, Vector3::UNIT_X, f32::INFINITY).is_some());
        assert_eq!(raycast(entity, origin, -Vector3::UNIT_X, 100.0), None);
        assert_eq!(raycast(entity, origin, Vector3::ZERO, 10.0), None);

        // Distances are world units: twice the scale, twice as far.
        with_world_mut(|w| {
            let mut global = w
                .get_component_mut::<WorldTransform3D>(acacia_core::Entity::from(entity))
                .expect("transform present");
            *global = acacia_ecs::engine::world_transform_3d(
                global.position().to_glam(),
                global.rotation().to_glam(),
                Vector3::splat(2.0).to_glam(),
            );
        });
        let (cell, _, distance, _, _) =
            raycast(entity, Vector3::new(2.0, 1.0, 1.0), Vector3::UNIT_X, 20.0).expect("a hit");
        assert_eq!(cell, Vector3Int::new(5, 0, 0));
        assert!((distance - 9.0).abs() < 1e-4, "{distance}");

        assert_eq!(
            raycast_status(entity, Vector3::splat(f32::NAN), Vector3::UNIT_X, 1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            raycast_status(entity, origin, Vector3::splat(f32::INFINITY), 1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            raycast_status(entity, origin, Vector3::UNIT_X, -1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            raycast_status(entity, origin, Vector3::UNIT_X, f32::NAN),
            StatusCode::InvalidArgument
        );

        let bare = spawn_tilemap(loaded_tileset(), &[]);
        assert_eq!(
            raycast_status(bare, origin, Vector3::UNIT_X, 1.0),
            StatusCode::MissingRequiredComponent
        );
    })
    .expect("no world is bound");
}

#[test]
fn ffi_collision_queries_read_the_tileset_defs() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let solid = Vector3Int::new(0, 0, 0);
        let open = Vector3Int::new(1, 0, 0);
        let entity = spawn_tilemap(
            loaded_tileset(),
            &[
                (solid, TileCell3D::new(0, CellOrientation::IDENTITY)),
                (open, TileCell3D::new(1, CellOrientation::IDENTITY)),
            ],
        );

        let cell_has = |cell: Vector3Int| {
            let mut has = Slot::new(u8::MAX);
            assert_eq!(
                acacia_tilemap3d_cell_has_collision(entity, cell.x, cell.y, cell.z, has.out()),
                StatusCode::Ok
            );
            has.get()
        };
        assert_eq!(cell_has(solid), 1);
        assert_eq!(cell_has(open), 0);
        assert_eq!(cell_has(Vector3Int::new(0, 1, 0)), 0);
        assert_eq!(cell_has(Vector3Int::new(90, 0, 0)), 0);

        let mut has = Slot::new(u8::MAX);
        assert_eq!(
            acacia_tilemap3d_tile_has_collision(entity, 0, has.out()),
            StatusCode::Ok
        );
        assert_eq!(has.get(), 1);
        assert_eq!(
            acacia_tilemap3d_tile_has_collision(entity, 1, has.out()),
            StatusCode::Ok
        );
        assert_eq!(has.get(), 0);
        for bad in [2, -1] {
            assert_eq!(
                acacia_tilemap3d_tile_has_collision(entity, bad, has.out()),
                StatusCode::InvalidArgument
            );
        }
        assert_eq!(
            acacia_tilemap3d_tile_has_collision(entity, 0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_has_collision: null pointer");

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
            acacia_tilemap3d_cell_has_collision(unloaded, 0, 0, 0, has.out()),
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

        let bool_of = acacia_tilemap3d_tile_property_bool;
        assert_eq!(scalar(bool_of, entity, 4, "solid"), Ok(Some(1)));
        // A missing key and a type mismatch both report not found, still Ok.
        assert_eq!(scalar(bool_of, entity, 4, "absent"), Ok(None));
        assert_eq!(scalar(bool_of, entity, 4, "damage"), Ok(None));
        assert_eq!(scalar(bool_of, entity, 0, "solid"), Err(StatusCode::InvalidArgument));

        let i64_of = acacia_tilemap3d_tile_property_i64;
        assert_eq!(scalar(i64_of, entity, 4, "damage"), Ok(Some(7)));
        assert_eq!(
            scalar(acacia_tilemap3d_tile_property_f64, entity, 4, "speed"),
            Ok(Some(0.5))
        );

        // The string lookup probes the length, then copies.
        let lookup = acacia_tilemap3d_tile_property_string;
        assert_eq!(string(lookup, entity, 4, "label", None), Ok((5, 1)));
        let mut buf = [0u8; 8];
        assert_eq!(string(lookup, entity, 4, "label", Some(&mut buf)), Ok((5, 1)));
        assert_eq!(&buf[..5], b"stone");

        let bad = [0xffu8, 0xfe];
        // SAFETY: `bad` holds 2 readable bytes.
        let invalid = unsafe { scalar_raw(i64_of, entity, 4, bad.as_ptr(), 2) };
        assert_eq!(invalid, Err(StatusCode::InvalidArgument));
        assert_eq!(peek_last_error(), "key_ptr: invalid UTF-8 at byte 0");

        // An empty key is an empty buffer, which the lookup refuses itself.
        // SAFETY: the key length is zero, so the null key is never read.
        let empty = unsafe { scalar_raw(i64_of, entity, 4, std::ptr::null(), 0) };
        assert_eq!(empty, Err(StatusCode::InvalidArgument));
        assert_eq!(peek_last_error(), "property key cannot be empty");
        // SAFETY: a null key with a nonzero length is refused before it is
        // read.
        let null = unsafe { scalar_raw(i64_of, entity, 4, std::ptr::null(), 3) };
        assert_eq!(null, Err(StatusCode::InvalidArgument));
        assert_eq!(peek_last_error(), "key_ptr: null pointer with length 3");

        // SAFETY: a null buffer with a nonzero length is refused before it is
        // written.
        let null = unsafe { string_raw(lookup, entity, 4, "label", std::ptr::null_mut(), 4) };
        assert_eq!(null, Err(StatusCode::InvalidArgument));
        assert_eq!(peek_last_error(), "out_buf: null pointer with length 4");
        let (key, mut value) = ("damage", Slot::new(0i64));
        // SAFETY: `key` holds 6 readable bytes.
        let status = unsafe { i64_of(entity, 4, key.as_ptr(), 6, value.out(), Out::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_found: null pointer");
    })
    .expect("no world is bound");
}

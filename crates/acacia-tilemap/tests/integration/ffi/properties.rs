//! Tile property lookups over FFI: each typed lookup matches only its own
//! value type, and the string lookup probes the length before it copies.

use acacia_tilemap::ffi::{
    acacia_tilemap_tile_property_bool, acacia_tilemap_tile_property_f64,
    acacia_tilemap_tile_property_i64, acacia_tilemap_tile_property_string,
};

use super::*;

#[test]
fn tile_property_lookups_enforce_exact_types() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let mut def = open_def();
        def.properties.insert("solid".into(), true.into());
        def.properties.insert("damage".into(), 7i64.into());
        def.properties.insert("speed".into(), 0.5f64.into());
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![def]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![TileCell::new(0)]);

        let (mut found, mut b, mut i, mut f) = (u8::MAX, u8::MAX, 0i64, 0f64);
        let key = "solid";
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_bool(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut b,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!((found, b), (1, 1));

        let key = "damage";
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_i64(
                    entity,
                    0,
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
                acacia_tilemap_tile_property_f64(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut f,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!(found, 1);
        assert_eq!(f, 0.5);

        // Missing key and type mismatch both report not-found, still Ok.
        let key = "absent";
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_bool(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut b,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!(found, 0);
        let key = "damage";
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_f64(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut f,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!(found, 0);

        // Out-of-range tile ids are an error, not a not-found.
        let key = "solid";
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_bool(
                    entity,
                    3,
                    key.as_ptr(),
                    key.len() as i32,
                    &mut b,
                    &mut found,
                )
            },
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn tile_property_string_probes_then_copies() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let mut def = open_def();
        def.properties.insert("kind".into(), "lava".into());
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![def]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![TileCell::new(0)]);

        let key = "kind";
        let (mut len, mut found) = (0i32, u8::MAX);
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_string(
                    entity,
                    0,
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
        assert_eq!((len, found), (4, 1));

        // Too-small buffer: length still reported, bytes untouched.
        let mut small = [0xAAu8; 2];
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_string(
                    entity,
                    0,
                    key.as_ptr(),
                    key.len() as i32,
                    small.as_mut_ptr(),
                    small.len() as i32,
                    &mut len,
                    &mut found,
                )
            },
            StatusCode::Ok
        );
        assert_eq!((len, found), (4, 1));
        assert_eq!(small, [0xAA, 0xAA]);

        let mut buf = [0u8; 4];
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_string(
                    entity,
                    0,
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
        assert_eq!((len, found), (4, 1));
        assert_eq!(&buf, b"lava");

        let key = "absent";
        assert_eq!(
            unsafe {
                acacia_tilemap_tile_property_string(
                    entity,
                    0,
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
        assert_eq!((len, found), (0, 0));
    })
    .expect("no world is bound");
}

//! Tile property lookups over FFI: each typed lookup matches only its own
//! value type, and the string lookup probes the length before it copies.

use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_tilemap::ffi::{
    acacia_tilemap_tile_property_bool, acacia_tilemap_tile_property_f64,
    acacia_tilemap_tile_property_i64, acacia_tilemap_tile_property_string,
};

use crate::property::{scalar, scalar_raw, string, string_raw};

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

        let bool_of = acacia_tilemap_tile_property_bool;
        assert_eq!(scalar(bool_of, entity, 0, "solid"), Ok(Some(1)));
        assert_eq!(
            scalar(acacia_tilemap_tile_property_i64, entity, 0, "damage"),
            Ok(Some(7))
        );
        assert_eq!(
            scalar(acacia_tilemap_tile_property_f64, entity, 0, "speed"),
            Ok(Some(0.5))
        );

        // Missing key and type mismatch both report not-found, still Ok.
        assert_eq!(scalar(bool_of, entity, 0, "absent"), Ok(None));
        assert_eq!(
            scalar(acacia_tilemap_tile_property_f64, entity, 0, "damage"),
            Ok(None)
        );

        // Out-of-range tile ids are an error, not a not-found.
        assert_eq!(
            scalar(bool_of, entity, 3, "solid"),
            Err(StatusCode::InvalidArgument)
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
        let lookup = acacia_tilemap_tile_property_string;

        assert_eq!(string(lookup, entity, 0, "kind", None), Ok((4, 1)));

        // Too-small buffer: length still reported, bytes untouched.
        let mut small = [0xAAu8; 2];
        assert_eq!(
            string(lookup, entity, 0, "kind", Some(&mut small)),
            Ok((4, 1))
        );
        assert_eq!(small, [0xAA, 0xAA]);

        let mut buf = [0u8; 4];
        assert_eq!(
            string(lookup, entity, 0, "kind", Some(&mut buf)),
            Ok((4, 1))
        );
        assert_eq!(&buf, b"lava");

        assert_eq!(
            string(lookup, entity, 0, "absent", Some(&mut buf)),
            Ok((0, 0))
        );
    })
    .expect("no world is bound");
}

#[test]
fn tile_property_lookups_name_the_bad_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let mut def = open_def();
        def.properties.insert("kind".into(), "lava".into());
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![def]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![TileCell::new(0)]);
        let bool_of = acacia_tilemap_tile_property_bool;

        // An empty key is an empty buffer, which the lookup refuses itself.
        // SAFETY: the key length is zero, so the null key is never read.
        let empty = unsafe { scalar_raw(bool_of, entity, 0, std::ptr::null(), 0) };
        assert_eq!(empty, Err(StatusCode::InvalidArgument));
        assert_eq!(peek_last_error(), "property key cannot be empty");

        // SAFETY: a null key with a nonzero length is refused before it is
        // read.
        let null = unsafe { scalar_raw(bool_of, entity, 0, std::ptr::null(), 3) };
        assert_eq!(null, Err(StatusCode::InvalidArgument));
        assert_eq!(peek_last_error(), "key_ptr: null pointer with length 3");

        let key = "kind";
        // SAFETY: a negative length is refused before `key` is read.
        let negative = unsafe { scalar_raw(bool_of, entity, 0, key.as_ptr(), -1) };
        assert_eq!(negative, Err(StatusCode::InvalidArgument));
        assert_eq!(peek_last_error(), "key_ptr: negative length -1");

        let lookup = acacia_tilemap_tile_property_string;
        // SAFETY: a null buffer with a nonzero length is refused before it is
        // written.
        let null = unsafe { string_raw(lookup, entity, 0, key, std::ptr::null_mut(), 4) };
        assert_eq!(null, Err(StatusCode::InvalidArgument));
        assert_eq!(peek_last_error(), "out_buf: null pointer with length 4");

        let mut found = Slot::new(u8::MAX);
        // SAFETY: `key` holds 4 readable bytes.
        let status = unsafe { bool_of(entity, 0, key.as_ptr(), 4, Out::null(), found.out()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_value: null pointer");
        assert_eq!(
            acacia_tilemap_tile_has_collision(entity, 0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_has_collision: null pointer");
    })
    .expect("no world is bound");
}

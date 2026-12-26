use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};

use crate::tiled_map::*;

fn tmj(extra: &str) -> String {
    format!(
        r#"{{
        "version": "1.10", "tiledversion": "1.10.0",
        "orientation": "hexagonal", "renderorder": "right-down",
        "width": 2, "height": 2, "tilewidth": 32, "tileheight": 28,
        {extra}
        "infinite": false, "tilesets": [], "layers": []
    }}"#
    )
}

fn tmx(extra: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.10" tiledversion="1.10.0" orientation="staggered" renderorder="right-down"
 width="2" height="2" tilewidth="32" tileheight="16" {extra} infinite="0">
</map>"#
    )
}

#[test]
fn stagger_fields_parse_from_both_formats_on_every_axis_and_index() {
    for (axis, axis_value) in [("x", TilemapStaggerAxis::X), ("y", TilemapStaggerAxis::Y)] {
        for (index, index_value) in [("odd", TilemapStaggerIndex::Odd), ("even", TilemapStaggerIndex::Even)] {
            let json = tmj(&format!(
                r#""staggeraxis": "{axis}", "staggerindex": "{index}", "hexsidelength": 14,"#
            ));
            let map = from_tmj_str(&json).unwrap();
            assert_eq!(map.orientation, Orientation::Hexagonal);
            assert_eq!((map.stagger_axis, map.stagger_index), (axis_value, index_value));
            assert_eq!(map.hex_side_length, 14);

            let xml = tmx(&format!(r#"staggeraxis="{axis}" staggerindex="{index}""#));
            let map = from_tmx_str(&xml).unwrap();
            assert_eq!(map.orientation, Orientation::Staggered);
            assert_eq!((map.stagger_axis, map.stagger_index), (axis_value, index_value));
            assert_eq!(map.hex_side_length, 0);
        }
    }
}

#[test]
fn absent_stagger_fields_take_the_tiled_defaults() {
    for map in [from_tmj_str(&tmj("")).unwrap(), from_tmx_str(&tmx("")).unwrap()] {
        assert_eq!(map.stagger_axis, TilemapStaggerAxis::Y);
        assert_eq!(map.stagger_index, TilemapStaggerIndex::Odd);
        assert_eq!(map.hex_side_length, 0);
    }
    let xml = tmx(r#"hexsidelength="9""#);
    assert_eq!(from_tmx_str(&xml).unwrap().hex_side_length, 9);
}

#[test]
fn unknown_stagger_values_are_refused() {
    for (json, field) in [
        (tmj(r#""staggeraxis": "z","#), "map.staggeraxis"),
        (tmj(r#""staggerindex": "third","#), "map.staggerindex"),
    ] {
        let err = from_tmj_str(&json).unwrap_err();
        assert!(
            matches!(err, TiledParseError::InvalidValue { field: ref f, .. } if f == field),
            "got: {err:?}"
        );
    }
    assert!(from_tmj_str(&tmj(r#""hexsidelength": -3,"#)).is_err());
    let err = from_tmx_str(&tmx(r#"staggeraxis="z""#)).unwrap_err();
    assert!(
        matches!(err, TiledParseError::InvalidValue { field: ref f, .. } if f == "map.staggeraxis"),
        "got: {err:?}"
    );
    assert!(from_tmx_str(&tmx(r#"hexsidelength="wide""#)).is_err());
}

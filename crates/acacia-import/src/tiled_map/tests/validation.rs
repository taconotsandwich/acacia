use crate::tiled_map::*;

use super::support::*;

#[test]
fn unsupported_layer_kind_returns_unsupported() {
    let json = r#"{
        "tiledversion": "1.10.0",
        "orientation": "orthogonal",
        "renderorder": "right-down",
        "width": 4, "height": 4,
        "tilewidth": 16, "tileheight": 16,
        "infinite": false,
        "tilesets": [],
        "layers": [{"type": "imagelayer", "id": 1, "name": "img"}]
    }"#;
    let err = from_tmj_str(json).unwrap_err();
    assert!(
        matches!(err, TiledParseError::Unsupported(ref s) if s == "imagelayer"),
        "got: {err:?}"
    );
}

#[test]
fn tmj_group_layer_returns_unsupported() {
    let json = r#"{
        "tiledversion": "1.10.0",
        "orientation": "orthogonal",
        "renderorder": "right-down",
        "width": 4, "height": 4,
        "tilewidth": 16, "tileheight": 16,
        "infinite": false,
        "tilesets": [],
        "layers": [{"type": "group", "id": 1, "name": "grp", "layers": []}]
    }"#;
    let err = from_tmj_str(json).unwrap_err();
    assert!(
        matches!(err, TiledParseError::Unsupported(ref s) if s.contains("group")),
        "got: {err:?}"
    );
}

#[test]
fn tmx_image_layer_returns_unsupported() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
 width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
<imagelayer id="1" name="bg">
    <image source="bg.png" width="64" height="64"/>
</imagelayer>
</map>"#;
    let err = from_tmx_str(xml).unwrap_err();
    assert!(
        matches!(err, TiledParseError::Unsupported(_)),
        "got: {err:?}"
    );
}

#[test]
fn tmx_group_layer_returns_unsupported() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
 width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
<group id="1" name="grp">
</group>
</map>"#;
    let err = from_tmx_str(xml).unwrap_err();
    assert!(
        matches!(err, TiledParseError::Unsupported(_)),
        "got: {err:?}"
    );
}

#[test]
fn from_str_dispatches_by_first_char() {
    let map_json = from_str(TMJ_MINIMAL_CSV).unwrap();
    let map_xml = from_str(TMX_MINIMAL_CSV).unwrap();
    assert_eq!(map_json, map_xml);
}

use crate::tiled_map::*;

use super::support::*;

#[test]
fn unsupported_layer_kind_returns_unsupported() {
    let json = r#"{
        "version": "1.10", "tiledversion": "1.10.0",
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
        "version": "1.10", "tiledversion": "1.10.0",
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
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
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
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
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

#[test]
fn tmj_accepts_numeric_supported_version() {
    let json = r#"{
        "version": 1,
        "orientation": "orthogonal",
        "renderorder": "right-down",
        "width": 1, "height": 1,
        "tilewidth": 16, "tileheight": 16,
        "infinite": false,
        "tilesets": [],
        "layers": [{
            "type": "tilelayer", "id": 1, "name": "ground",
            "width": 1, "height": 1, "encoding": "csv", "data": [0]
        }]
    }"#;

    assert_eq!(from_tmj_str(json).unwrap().version, "1");
}

#[test]
fn map_version_is_required_and_supported() {
    let missing_json = TMJ_MINIMAL_CSV.replace(r#""version": "1.10", "#, "");
    assert!(matches!(
        from_tmj_str(&missing_json),
        Err(TiledParseError::MissingField(field)) if field == "map.version"
    ));

    let unsupported_json = TMJ_MINIMAL_CSV.replace(r#""version": "1.10""#, r#""version": 999"#);
    assert!(matches!(
        from_tmj_str(&unsupported_json),
        Err(TiledParseError::InvalidValue { field, .. }) if field == "map.version"
    ));

    let missing_xml = TMX_MINIMAL_CSV.replace(r#" version="1.10""#, "");
    assert!(matches!(
        from_tmx_str(&missing_xml),
        Err(TiledParseError::MissingField(field)) if field == "map.version"
    ));

    let unsupported_xml = TMX_MINIMAL_CSV.replace(r#"version="1.10""#, r#"version="999.0""#);
    assert!(matches!(
        from_tmx_str(&unsupported_xml),
        Err(TiledParseError::InvalidValue { field, .. }) if field == "map.version"
    ));
}

#[test]
fn tmj_layers_require_type_and_tile_encoding() {
    let missing_type = TMJ_MINIMAL_CSV.replace(r#""type": "tilelayer","#, "");
    assert!(matches!(
        from_tmj_str(&missing_type),
        Err(TiledParseError::MissingField(field)) if field == "layer.type"
    ));

    let missing_encoding = TMJ_MINIMAL_CSV.replace(r#""encoding": "csv", "#, "");
    assert!(matches!(
        from_tmj_str(&missing_encoding),
        Err(TiledParseError::MissingField(field)) if field == "layer.encoding"
    ));
}

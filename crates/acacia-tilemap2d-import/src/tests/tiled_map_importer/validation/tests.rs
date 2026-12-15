use super::*;

fn map_with_layer(layer: serde_json::Value) -> TiledMap {
    let map = serde_json::json!({
        "version": "1.10", "tiledversion": "1.10.0",
        "orientation": "orthogonal",
        "renderorder": "right-down",
        "width": 1,
        "height": 1,
        "tilewidth": 16,
        "tileheight": 16,
        "infinite": false,
        "tilesets": [],
        "layers": [layer]
    });
    crate::tiled_map::from_tmj_str(&map.to_string()).expect("parse test map")
}

fn tile_layer() -> serde_json::Value {
    serde_json::json!({
        "type": "tilelayer",
        "id": 1,
        "name": "ground",
        "width": 1,
        "height": 1,
        "encoding": "csv", "data": [0]
    })
}

fn object_layer() -> serde_json::Value {
    serde_json::json!({
        "type": "objectgroup",
        "id": 1,
        "name": "objects",
        "objects": []
    })
}

#[test]
fn default_layer_semantics_are_supported() {
    validate_supported_map(&map_with_layer(tile_layer())).unwrap();
    validate_supported_map(&map_with_layer(object_layer())).unwrap();
}

#[test]
fn hidden_layers_are_rejected() {
    let mut layer = tile_layer();
    layer["visible"] = false.into();
    let error = validate_supported_map(&map_with_layer(layer)).unwrap_err();
    assert!(error.to_string().contains("layer 'ground' is hidden"));
}

#[test]
fn partial_layer_opacity_is_rejected() {
    let mut layer = tile_layer();
    layer["opacity"] = 0.5.into();
    let error = validate_supported_map(&map_with_layer(layer)).unwrap_err();
    assert!(error.to_string().contains("opacity 0.5"));
}

#[test]
fn tile_transform_flags_are_supported() {
    let mut layer = tile_layer();
    layer["data"] = serde_json::json!([0xE000_0001u32]);
    validate_supported_map(&map_with_layer(layer)).unwrap();
}

#[test]
fn hex_rotation_flag_is_rejected() {
    let mut layer = tile_layer();
    layer["data"] = serde_json::json!([0x1000_0001u32]);
    let error = validate_supported_map(&map_with_layer(layer)).unwrap_err();
    assert!(error.to_string().contains("120-degree rotation flag"));
}

#[test]
fn hidden_objects_are_rejected() {
    let mut layer = object_layer();
    layer["objects"] = serde_json::json!([{
        "id": 7,
        "name": "secret",
        "visible": false,
        "x": 0,
        "y": 0,
        "width": 4,
        "height": 4
    }]);
    let error = validate_supported_map(&map_with_layer(layer)).unwrap_err();
    assert!(error.to_string().contains("object 'secret'"));
}

#[test]
fn tile_object_transform_flags_are_rejected() {
    let mut layer = object_layer();
    layer["objects"] = serde_json::json!([{
        "id": 8,
        "name": "flipped",
        "gid": 0x4000_0001u32,
        "x": 0,
        "y": 0
    }]);
    let error = validate_supported_map(&map_with_layer(layer)).unwrap_err();
    assert!(error.to_string().contains("tile object 'flipped'"));
}

#[test]
fn untransformed_tile_object_is_accepted() {
    let mut layer = object_layer();
    layer["objects"] = serde_json::json!([{
        "id": 9,
        "name": "plain",
        "gid": 1u32,
        "x": 0,
        "y": 0
    }]);
    validate_supported_map(&map_with_layer(layer)).expect("plain tile object without transform bits must pass");
}

use acacia_asset::AssetRegistryError;

use crate::tiled_map::{Layer, ObjectShape, TiledMap};

const GID_TRANSFORM_MASK: u32 = 0xF000_0000;
const GID_HEX_ROTATION: u32 = 0x1000_0000;

pub(super) fn validate_supported_map(map: &TiledMap) -> Result<(), AssetRegistryError> {
    for layer in &map.layers {
        match layer {
            Layer::Tile(layer) => {
                validate_layer_style(&layer.name, layer.visible, layer.opacity)?;
                for (index, gid) in layer.data.iter().copied().enumerate() {
                    if gid & GID_HEX_ROTATION == 0 {
                        continue;
                    }
                    let x = index % layer.width as usize;
                    let y = index / layer.width as usize;
                    return unsupported(format!(
                        "tile layer '{}' cell ({x}, {y}) uses the hexagonal 120-degree rotation flag in GID {gid:#010x}",
                        layer.name
                    ));
                }
            }
            Layer::Object(layer) => {
                validate_layer_style(&layer.name, layer.visible, layer.opacity)?;
                for object in &layer.objects {
                    if !object.visible {
                        return unsupported(format!(
                            "object '{}' (id={}) in layer '{}' is hidden",
                            object.name, object.id, layer.name
                        ));
                    }
                    if let ObjectShape::Tile { gid } = &object.shape {
                        if *gid & GID_TRANSFORM_MASK != 0 {
                            return unsupported(format!(
                                "tile object '{}' (id={}) in layer '{}' uses transform flags in GID {gid:#010x}",
                                object.name, object.id, layer.name
                            ));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn validate_layer_style(name: &str, visible: bool, opacity: f64) -> Result<(), AssetRegistryError> {
    if !visible {
        return unsupported(format!("layer '{name}' is hidden"));
    }
    if opacity != 1.0 {
        return unsupported(format!(
            "layer '{name}' has opacity {opacity}; only 1.0 is supported"
        ));
    }
    Ok(())
}

fn unsupported(message: String) -> Result<(), AssetRegistryError> {
    Err(AssetRegistryError::Import(format!(
        "unsupported Tiled map feature: {message}"
    )))
}

#[cfg(test)]
mod tests {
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
}

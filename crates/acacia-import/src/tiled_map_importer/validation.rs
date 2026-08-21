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
#[path = "../tests/tiled_map_importer/validation/tests.rs"]
mod tests;

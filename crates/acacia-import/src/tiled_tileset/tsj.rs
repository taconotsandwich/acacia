use serde_json::Value;

use super::{
    TileAnimationFrame, TileDef, TiledTileset, TilesetImage, image_collection_error,
    normalize_grid, validate_v1_version,
};
use crate::tiled_map::TiledParseError;
use crate::tiled_object::json::{self, parse_object, parse_properties};

pub(super) fn parse_value(
    value: &Value,
    require_version: bool,
) -> Result<TiledTileset, TiledParseError> {
    if require_version {
        let version = match value.get("version") {
            Some(Value::String(version)) => version.clone(),
            Some(Value::Number(version)) => version.to_string(),
            Some(other) => {
                return Err(TiledParseError::InvalidValue {
                    field: "tileset.version".to_string(),
                    value: other.to_string(),
                });
            }
            None => return Err(TiledParseError::MissingField("tileset.version".to_string())),
        };
        validate_v1_version("tileset.version", &version)?;
    }
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let tile_width = required_u32(value, "tilewidth")?;
    let tile_height = required_u32(value, "tileheight")?;
    let tile_count = optional_u32(value, "tilecount");
    let columns = optional_u32(value, "columns");
    let spacing = optional_u32(value, "spacing");
    let margin = optional_u32(value, "margin");

    let tile_values = value
        .get("tiles")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    if tile_values.iter().any(|tile| tile.get("image").is_some()) {
        return Err(image_collection_error());
    }

    let image_value = value
        .get("image")
        .ok_or_else(|| TiledParseError::MissingField("tileset.image".to_string()))?;
    let image_source = image_value.as_str().unwrap_or("").to_string();
    if image_source.is_empty() {
        return Err(TiledParseError::MissingField(
            "tileset.image source".to_string(),
        ));
    }

    let image = TilesetImage {
        source: image_source,
        width: optional_u32(value, "imagewidth").max(optional_u32(image_value, "width")),
        height: optional_u32(value, "imageheight").max(optional_u32(image_value, "height")),
    };

    let tiles = tile_values
        .iter()
        .map(parse_tile)
        .collect::<Result<Vec<_>, _>>()?;
    let properties = parse_properties(value.get("properties"))?;

    let mut tileset = TiledTileset {
        name,
        tile_width,
        tile_height,
        tile_count,
        columns,
        spacing,
        margin,
        image,
        tiles,
        properties,
    };
    normalize_grid(&mut tileset)?;
    Ok(tileset)
}

fn parse_tile(value: &Value) -> Result<TileDef, TiledParseError> {
    if let Some(value) = value.get("type") {
        return Err(TiledParseError::InvalidValue {
            field: "tile.type".to_string(),
            value: value.to_string(),
        });
    }
    let id = required_u32(value, "id")?;
    let class = value
        .get("class")
        .and_then(Value::as_str)
        .map(str::to_string);

    let collision = value
        .get("objectgroup")
        .and_then(|group| group.get("objects"))
        .and_then(Value::as_array)
        .map(|objects| {
            objects
                .iter()
                .map(parse_object)
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();

    Ok(TileDef {
        id,
        class,
        collision,
        properties: parse_properties(value.get("properties"))?,
        animation: parse_animation(value)?,
    })
}

fn parse_animation(tile: &Value) -> Result<Vec<TileAnimationFrame>, TiledParseError> {
    let Some(frames) = json::optional_array(tile, "animation", "tile.animation")? else {
        return Ok(Vec::new());
    };
    frames
        .iter()
        .map(|frame| {
            Ok(TileAnimationFrame {
                tile_id: json::required_u32(frame, "tileid", "tile.animation.frame.tileid")?,
                duration_ms: json::required_u32(
                    frame,
                    "duration",
                    "tile.animation.frame.duration",
                )?,
            })
        })
        .collect()
}

fn required_u32(value: &Value, field: &str) -> Result<u32, TiledParseError> {
    value
        .get(field)
        .and_then(Value::as_u64)
        .map(|value| value as u32)
        .ok_or_else(|| TiledParseError::MissingField(field.to_string()))
}

fn optional_u32(value: &Value, field: &str) -> u32 {
    value.get(field).and_then(Value::as_u64).unwrap_or(0) as u32
}

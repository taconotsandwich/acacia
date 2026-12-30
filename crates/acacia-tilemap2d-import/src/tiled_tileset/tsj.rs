use acacia_core::Color32;
use acacia_tilemap_core::AutoTileTransforms;
use serde_json::Value;

use super::{
    TileAnimationFrame, TileDef, TiledTileset, TiledWangColor, TiledWangSet, TiledWangTile, TilesetImage,
    default_probability, image_collection_error, normalize_grid, parse_probability, parse_wang_mode,
    validate_v1_version, validate_wang_set_structure,
};
use crate::tiled_map::{TiledParseError, parse_tiled_color};
use crate::tiled_object::json::{self, parse_object, parse_properties};

pub(super) fn parse_value(value: &Value, require_version: bool) -> Result<TiledTileset, TiledParseError> {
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
    let name = value.get("name").and_then(Value::as_str).unwrap_or("").to_string();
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
        return Err(TiledParseError::MissingField("tileset.image source".to_string()));
    }

    let image = TilesetImage {
        source: image_source,
        width: optional_u32(value, "imagewidth").max(optional_u32(image_value, "width")),
        height: optional_u32(value, "imageheight").max(optional_u32(image_value, "height")),
    };

    let tiles = tile_values.iter().map(parse_tile).collect::<Result<Vec<_>, _>>()?;
    let properties = parse_properties(value.get("properties"))?;
    let transformations = parse_transformations(value.get("transformations"))?;
    let wang_sets = parse_wang_sets(value.get("wangsets"))?;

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
        transformations,
        wang_sets,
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
    let class = value.get("class").and_then(Value::as_str).map(str::to_string);

    let collision = value
        .get("objectgroup")
        .and_then(|group| group.get("objects"))
        .and_then(Value::as_array)
        .map(|objects| objects.iter().map(parse_object).collect::<Result<Vec<_>, _>>())
        .transpose()?
        .unwrap_or_default();

    let probability = match value.get("probability") {
        None => default_probability(),
        Some(raw) => {
            let number = raw.as_f64().ok_or_else(|| TiledParseError::InvalidValue {
                field: "tile.probability".to_string(),
                value: raw.to_string(),
            })?;
            parse_probability(number)?
        }
    };

    Ok(TileDef {
        id,
        class,
        collision,
        properties: parse_properties(value.get("properties"))?,
        animation: parse_animation(value)?,
        probability,
    })
}

fn parse_transformations(value: Option<&Value>) -> Result<AutoTileTransforms, TiledParseError> {
    let Some(value) = value else {
        return Ok(AutoTileTransforms::default());
    };
    let Some(object) = value.as_object() else {
        return Err(TiledParseError::InvalidValue {
            field: "tileset.transformations".to_string(),
            value: value.to_string(),
        });
    };
    let flag = |key: &str| -> Result<bool, TiledParseError> {
        match object.get(key) {
            None => Ok(false),
            Some(Value::Bool(flag)) => Ok(*flag),
            Some(other) => Err(TiledParseError::InvalidValue {
                field: format!("tileset.transformations.{key}"),
                value: other.to_string(),
            }),
        }
    };
    Ok(AutoTileTransforms {
        flip_horizontal: flag("hflip")?,
        flip_vertical: flag("vflip")?,
        rotate: flag("rotate")?,
        prefer_untransformed: flag("preferuntransformed")?,
    })
}

fn parse_wang_sets(value: Option<&Value>) -> Result<Vec<TiledWangSet>, TiledParseError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let Some(array) = value.as_array() else {
        return Err(TiledParseError::InvalidValue {
            field: "tileset.wangsets".to_string(),
            value: value.to_string(),
        });
    };
    array.iter().map(parse_wang_set).collect()
}

fn parse_wang_set(value: &Value) -> Result<TiledWangSet, TiledParseError> {
    let name = value.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let mode_raw = value
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| TiledParseError::MissingField("wangset.type".to_string()))?;
    let mode = parse_wang_mode(mode_raw)?;
    let colors = match value.get("colors") {
        None => Vec::new(),
        Some(raw) => raw
            .as_array()
            .ok_or_else(|| TiledParseError::InvalidValue {
                field: "wangset.colors".to_string(),
                value: raw.to_string(),
            })?
            .iter()
            .map(parse_wang_color)
            .collect::<Result<Vec<_>, _>>()?,
    };
    let tiles = match value.get("wangtiles") {
        None => Vec::new(),
        Some(raw) => raw
            .as_array()
            .ok_or_else(|| TiledParseError::InvalidValue {
                field: "wangset.wangtiles".to_string(),
                value: raw.to_string(),
            })?
            .iter()
            .map(parse_wang_tile)
            .collect::<Result<Vec<_>, _>>()?,
    };
    let set = TiledWangSet {
        name,
        mode,
        colors,
        tiles,
    };
    validate_wang_set_structure(&set)?;
    Ok(set)
}

fn parse_wang_color(value: &Value) -> Result<TiledWangColor, TiledParseError> {
    let name = value.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let color = match value.get("color").and_then(Value::as_str) {
        Some(raw) if !raw.is_empty() => parse_tiled_color("wangcolor.color", raw)?,
        _ => Color32::new(255, 255, 255, 255),
    };
    Ok(TiledWangColor { name, color })
}

fn parse_wang_tile(value: &Value) -> Result<TiledWangTile, TiledParseError> {
    let tile_id = json::required_u32(value, "tileid", "wangtile.tileid")?;
    let raw_ids = value
        .get("wangid")
        .and_then(Value::as_array)
        .ok_or_else(|| TiledParseError::MissingField("wangtile.wangid".to_string()))?;
    if raw_ids.len() != 8 {
        return Err(TiledParseError::InvalidValue {
            field: "wangtile.wangid".to_string(),
            value: value.to_string(),
        });
    }
    let mut wang_id = [0_u8; 8];
    for (slot, entry) in raw_ids.iter().enumerate() {
        wang_id[slot] =
            entry
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .ok_or_else(|| TiledParseError::InvalidValue {
                    field: "wangtile.wangid".to_string(),
                    value: entry.to_string(),
                })?;
    }
    Ok(TiledWangTile { tile_id, wang_id })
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
                duration_ms: json::required_u32(frame, "duration", "tile.animation.frame.duration")?,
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

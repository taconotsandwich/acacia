use serde_json::Value;

use crate::tiled_object::json::{parse_object, parse_properties};
use crate::tiled_tileset::from_tsj_value;

use super::common::{
    decode_base64_tile_data, parse_orientation, parse_render_order, parse_stagger_axis, parse_stagger_index,
    parse_tiled_color, req_u32, required_v1_json_version,
};
use super::{Layer, ObjectLayer, TileLayer, TiledMap, TiledParseError, TilesetRef};

pub(super) fn parse_tmj_str(json: &str) -> Result<TiledMap, TiledParseError> {
    let v: Value = serde_json::from_str(json)?;
    parse_tmj_map(&v)
}

// ─── TMJ (JSON) parser ────────────────────────────────────────────────────────

fn parse_tmj_map(v: &Value) -> Result<TiledMap, TiledParseError> {
    let version = required_v1_json_version(v)?;

    let orientation = parse_orientation(&optional_string(v, "orientation", "orthogonal", "map.orientation")?)?;

    let render_order = parse_render_order(&optional_string(v, "renderorder", "right-down", "map.renderorder")?)?;

    let width = req_u32(v, "width")?;
    let height = req_u32(v, "height")?;
    let tile_width = req_u32(v, "tilewidth")?;
    let tile_height = req_u32(v, "tileheight")?;
    let stagger_axis = parse_stagger_axis(&optional_string(v, "staggeraxis", "y", "map.staggeraxis")?)?;
    let stagger_index = parse_stagger_index(&optional_string(v, "staggerindex", "odd", "map.staggerindex")?)?;
    let hex_side_length = match v.get("hexsidelength") {
        Some(_) => req_u32(v, "hexsidelength")?,
        None => 0,
    };
    let infinite = optional_bool(v, "infinite", false, "map.infinite")?;

    let mut tilesets = Vec::new();
    if let Some(arr) = optional_array(v, "tilesets", "map.tilesets")? {
        for ts in arr {
            tilesets.push(parse_tmj_tileset_ref(ts)?);
        }
    }

    let mut layers = Vec::new();
    if let Some(arr) = optional_array(v, "layers", "map.layers")? {
        for layer in arr {
            let kind = layer
                .get("type")
                .and_then(|x| x.as_str())
                .ok_or_else(|| TiledParseError::MissingField("layer.type".to_string()))?;
            match kind {
                "tilelayer" => layers.push(Layer::Tile(parse_tmj_tile_layer(layer)?)),
                "objectgroup" => layers.push(Layer::Object(parse_object_layer(layer)?)),
                "imagelayer" => return Err(TiledParseError::Unsupported("imagelayer".to_string())),
                "group" => return Err(TiledParseError::Unsupported("group".to_string())),
                other => return Err(TiledParseError::Unsupported(other.to_string())),
            }
        }
    }

    let properties = parse_properties(v.get("properties"))?;

    Ok(TiledMap {
        version,
        orientation,
        render_order,
        width,
        height,
        tile_width,
        tile_height,
        stagger_axis,
        stagger_index,
        hex_side_length,
        infinite,
        tilesets,
        layers,
        properties,
    })
}

fn parse_tmj_tileset_ref(value: &Value) -> Result<TilesetRef, TiledParseError> {
    let first_gid = req_u32(value, "firstgid")?;
    if let Some(source) = optional_string_value(value, "source", "tileset.source")? {
        return Ok(TilesetRef::External { first_gid, source });
    }

    Ok(TilesetRef::Embedded {
        first_gid,
        tileset: from_tsj_value(value)?,
    })
}

fn parse_tmj_tile_layer(v: &Value) -> Result<TileLayer, TiledParseError> {
    let id = req_u32(v, "id")?;
    let name = optional_string(v, "name", "", "layer.name")?;
    let width = req_u32(v, "width")?;
    let height = req_u32(v, "height")?;
    let offset_x = optional_f64(v, "offsetx", 0.0, "layer.offsetx")?;
    let offset_y = optional_f64(v, "offsety", 0.0, "layer.offsety")?;
    let opacity = optional_f64(v, "opacity", 1.0, "layer.opacity")?;
    let visible = optional_bool(v, "visible", true, "layer.visible")?;
    let tint_color = optional_string_value(v, "tintcolor", "layer.tintcolor")?
        .map(|value| parse_tiled_color("layer.tintcolor", &value))
        .transpose()?;

    let data = parse_tmj_tile_data(v, width, height)?;
    let properties = parse_properties(v.get("properties"))?;

    Ok(TileLayer {
        id,
        name,
        width,
        height,
        offset_x,
        offset_y,
        opacity,
        visible,
        tint_color,
        data,
        properties,
    })
}

fn parse_tmj_tile_data(v: &Value, width: u32, height: u32) -> Result<Vec<u32>, TiledParseError> {
    let expected = (width as usize) * (height as usize);
    let encoding = v
        .get("encoding")
        .and_then(Value::as_str)
        .ok_or_else(|| TiledParseError::MissingField("layer.encoding".to_string()))?;

    if let Some(data_str) = v.get("data").and_then(|x| x.as_str()) {
        if encoding != "base64" {
            return Err(TiledParseError::InvalidValue {
                field: "layer.encoding".to_string(),
                value: encoding.to_string(),
            });
        }
        let compression = optional_string(v, "compression", "none", "layer.compression")?;
        let gids = decode_base64_tile_data(data_str, encoding, &compression)?;
        if gids.len() != expected {
            return Err(TiledParseError::TileDataLength {
                expected,
                actual: gids.len(),
            });
        }
        return Ok(gids);
    }

    if let Some(arr) = v.get("data").and_then(|x| x.as_array()) {
        if encoding != "csv" {
            return Err(TiledParseError::InvalidValue {
                field: "layer.encoding".to_string(),
                value: encoding.to_string(),
            });
        }
        let gids = arr
            .iter()
            .map(|value| {
                value
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| TiledParseError::InvalidValue {
                        field: "layer.data".to_string(),
                        value: value.to_string(),
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if gids.len() != expected {
            return Err(TiledParseError::TileDataLength {
                expected,
                actual: gids.len(),
            });
        }
        return Ok(gids);
    }

    Err(TiledParseError::MissingField("layer.data".to_string()))
}

fn parse_object_layer(v: &Value) -> Result<ObjectLayer, TiledParseError> {
    let id = req_u32(v, "id")?;
    let name = optional_string(v, "name", "", "layer.name")?;
    let offset_x = optional_f64(v, "offsetx", 0.0, "layer.offsetx")?;
    let offset_y = optional_f64(v, "offsety", 0.0, "layer.offsety")?;
    let opacity = optional_f64(v, "opacity", 1.0, "layer.opacity")?;
    let visible = optional_bool(v, "visible", true, "layer.visible")?;

    let mut objects = Vec::new();
    if let Some(arr) = optional_array(v, "objects", "layer.objects")? {
        for obj in arr {
            objects.push(parse_object(obj)?);
        }
    }

    let properties = parse_properties(v.get("properties"))?;

    Ok(ObjectLayer {
        id,
        name,
        offset_x,
        offset_y,
        opacity,
        visible,
        objects,
        properties,
    })
}

fn optional_string(value: &Value, key: &str, default: &str, field: &str) -> Result<String, TiledParseError> {
    Ok(optional_string_value(value, key, field)?.unwrap_or_else(|| default.to_string()))
}

fn optional_string_value(value: &Value, key: &str, field: &str) -> Result<Option<String>, TiledParseError> {
    match value.get(key) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(value) => Err(TiledParseError::InvalidValue {
            field: field.to_string(),
            value: value.to_string(),
        }),
    }
}

fn optional_f64(value: &Value, key: &str, default: f64, field: &str) -> Result<f64, TiledParseError> {
    match value.get(key) {
        None => Ok(default),
        Some(value) => value.as_f64().ok_or_else(|| TiledParseError::InvalidValue {
            field: field.to_string(),
            value: value.to_string(),
        }),
    }
}

fn optional_bool(value: &Value, key: &str, default: bool, field: &str) -> Result<bool, TiledParseError> {
    match value.get(key) {
        None => Ok(default),
        Some(value) => value.as_bool().ok_or_else(|| TiledParseError::InvalidValue {
            field: field.to_string(),
            value: value.to_string(),
        }),
    }
}

fn optional_array<'a>(value: &'a Value, key: &str, field: &str) -> Result<Option<&'a Vec<Value>>, TiledParseError> {
    match value.get(key) {
        None => Ok(None),
        Some(value) => value.as_array().map(Some).ok_or_else(|| TiledParseError::InvalidValue {
            field: field.to_string(),
            value: value.to_string(),
        }),
    }
}

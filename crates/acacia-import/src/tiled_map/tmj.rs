use serde_json::Value;

use crate::tiled_object::json::{parse_object, parse_properties};
use crate::tiled_tileset::from_tsj_value;

use super::common::{
    decode_base64_tile_data, parse_orientation, parse_render_order, req_u32,
    required_v1_json_version,
};
use super::{Layer, ObjectLayer, TileLayer, TiledMap, TiledParseError, TilesetRef};

pub(super) fn parse_tmj_str(json: &str) -> Result<TiledMap, TiledParseError> {
    let v: Value = serde_json::from_str(json)?;
    parse_tmj_map(&v)
}

// ─── TMJ (JSON) parser ────────────────────────────────────────────────────────

fn parse_tmj_map(v: &Value) -> Result<TiledMap, TiledParseError> {
    let version = required_v1_json_version(v)?;

    let orientation = parse_orientation(
        v.get("orientation")
            .and_then(|x| x.as_str())
            .unwrap_or("orthogonal"),
    )?;

    let render_order = parse_render_order(
        v.get("renderorder")
            .and_then(|x| x.as_str())
            .unwrap_or("right-down"),
    )?;

    let width = req_u32(v, "width")?;
    let height = req_u32(v, "height")?;
    let tile_width = req_u32(v, "tilewidth")?;
    let tile_height = req_u32(v, "tileheight")?;
    let infinite = v.get("infinite").and_then(|x| x.as_bool()).unwrap_or(false);

    let mut tilesets = Vec::new();
    if let Some(arr) = v.get("tilesets").and_then(|x| x.as_array()) {
        for ts in arr {
            tilesets.push(parse_tmj_tileset_ref(ts)?);
        }
    }

    let mut layers = Vec::new();
    if let Some(arr) = v.get("layers").and_then(|x| x.as_array()) {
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
        infinite,
        tilesets,
        layers,
        properties,
    })
}

fn parse_tmj_tileset_ref(value: &Value) -> Result<TilesetRef, TiledParseError> {
    let first_gid = req_u32(value, "firstgid")?;
    if let Some(source) = value.get("source").and_then(Value::as_str) {
        return Ok(TilesetRef::External {
            first_gid,
            source: source.to_string(),
        });
    }

    Ok(TilesetRef::Embedded {
        first_gid,
        tileset: from_tsj_value(value)?,
    })
}

fn parse_tmj_tile_layer(v: &Value) -> Result<TileLayer, TiledParseError> {
    let id = req_u32(v, "id")?;
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let width = req_u32(v, "width")?;
    let height = req_u32(v, "height")?;
    let offset_x = v.get("offsetx").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let offset_y = v.get("offsety").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let opacity = v.get("opacity").and_then(|x| x.as_f64()).unwrap_or(1.0);
    let visible = v.get("visible").and_then(|x| x.as_bool()).unwrap_or(true);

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
        let compression = v
            .get("compression")
            .and_then(|x| x.as_str())
            .unwrap_or("none");
        let gids = decode_base64_tile_data(data_str, encoding, compression)?;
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
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let offset_x = v.get("offsetx").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let offset_y = v.get("offsety").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let opacity = v.get("opacity").and_then(|x| x.as_f64()).unwrap_or(1.0);
    let visible = v.get("visible").and_then(|x| x.as_bool()).unwrap_or(true);

    let mut objects = Vec::new();
    if let Some(arr) = v.get("objects").and_then(|x| x.as_array()) {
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

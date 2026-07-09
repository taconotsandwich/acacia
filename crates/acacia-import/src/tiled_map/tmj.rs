use std::collections::BTreeMap;

use serde_json::Value;

use super::common::{
    decode_base64_tile_data, parse_orientation, parse_property_value, parse_render_order, req_u32,
};
use super::{
    EmbeddedTileset, Layer, ObjectLayer, ObjectShape, PropertyValue, TileDef, TileLayer, TiledMap,
    TiledObject, TiledParseError, TilesetImage, TilesetRef,
};

pub(super) fn parse_tmj_str(json: &str) -> Result<TiledMap, TiledParseError> {
    let v: Value = serde_json::from_str(json)?;
    parse_tmj_map(&v)
}

// ─── TMJ (JSON) parser ────────────────────────────────────────────────────────

fn parse_tmj_map(v: &Value) -> Result<TiledMap, TiledParseError> {
    let version = v
        .get("tiledversion")
        .or_else(|| v.get("version"))
        .and_then(|x| x.as_str())
        .unwrap_or("1.0")
        .to_string();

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
                .unwrap_or("tilelayer");
            match kind {
                "tilelayer" => layers.push(Layer::Tile(parse_tmj_tile_layer(layer)?)),
                "objectgroup" => layers.push(Layer::Object(parse_tmj_object_layer(layer)?)),
                "imagelayer" => return Err(TiledParseError::Unsupported("imagelayer".to_string())),
                "group" => return Err(TiledParseError::Unsupported("group".to_string())),
                other => return Err(TiledParseError::Unsupported(other.to_string())),
            }
        }
    }

    let properties = parse_tmj_properties(v.get("properties"))?;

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

fn parse_tmj_tileset_ref(v: &Value) -> Result<TilesetRef, TiledParseError> {
    let first_gid = req_u32(v, "firstgid")?;
    if let Some(source) = v.get("source").and_then(|x| x.as_str()) {
        return Ok(TilesetRef::External {
            first_gid,
            source: source.to_string(),
        });
    }
    // Embedded
    let tileset = parse_tmj_embedded_tileset(v)?;
    Ok(TilesetRef::Embedded { first_gid, tileset })
}

fn parse_tmj_embedded_tileset(v: &Value) -> Result<EmbeddedTileset, TiledParseError> {
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let tile_width = req_u32(v, "tilewidth")?;
    let tile_height = req_u32(v, "tileheight")?;
    let mut tile_count = v.get("tilecount").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
    let mut columns = v.get("columns").and_then(|x| x.as_u64()).unwrap_or(0) as u32;

    let image_obj = v
        .get("image")
        .ok_or_else(|| TiledParseError::MissingField("tileset.image".to_string()))?;
    let img_source = image_obj
        .as_str()
        .unwrap_or_else(|| {
            image_obj
                .get("source")
                .and_then(|x| x.as_str())
                .unwrap_or("")
        })
        .to_string();

    let img_width = v.get("imagewidth").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
    let img_height = v.get("imageheight").and_then(|x| x.as_u64()).unwrap_or(0) as u32;

    let image = TilesetImage {
        source: img_source,
        width: img_width,
        height: img_height,
    };

    // Pre-Tiled-1.0 tilesets may omit `tilecount` and `columns`. Derive them
    // from image dimensions using integer division (partial tiles are ignored,
    // mirroring Tiled's own behaviour).
    if tile_count == 0 && tile_width > 0 && tile_height > 0 && img_width > 0 && img_height > 0 {
        columns = img_width / tile_width;
        tile_count = columns * (img_height / tile_height);
    }

    let mut tiles = Vec::new();
    if let Some(arr) = v.get("tiles").and_then(|x| x.as_array()) {
        for tile_v in arr {
            tiles.push(parse_tmj_tile_def(tile_v)?);
        }
    }

    let properties = parse_tmj_properties(v.get("properties"))?;

    Ok(EmbeddedTileset {
        name,
        tile_width,
        tile_height,
        tile_count,
        columns,
        image,
        tiles,
        properties,
    })
}

fn parse_tmj_tile_def(v: &Value) -> Result<TileDef, TiledParseError> {
    let id = req_u32(v, "id")?;
    let class = v
        .get("type")
        .or_else(|| v.get("class"))
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());

    let mut collision = Vec::new();
    if let Some(og) = v.get("objectgroup") {
        if let Some(objects) = og.get("objects").and_then(|x| x.as_array()) {
            for obj in objects {
                collision.push(parse_tmj_object(obj)?);
            }
        }
    }

    let properties = parse_tmj_properties(v.get("properties"))?;

    Ok(TileDef {
        id,
        class,
        collision,
        properties,
    })
}

fn parse_tmj_tile_layer(v: &Value) -> Result<TileLayer, TiledParseError> {
    let id = v.get("id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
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
    let properties = parse_tmj_properties(v.get("properties"))?;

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

    // Check for base64-encoded chunk data first
    if let Some(data_str) = v.get("data").and_then(|x| x.as_str()) {
        let encoding = v
            .get("encoding")
            .and_then(|x| x.as_str())
            .unwrap_or("base64");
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

    // JSON array of gids (CSV-equivalent)
    if let Some(arr) = v.get("data").and_then(|x| x.as_array()) {
        let gids: Vec<u32> = arr.iter().map(|x| x.as_u64().unwrap_or(0) as u32).collect();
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

fn parse_tmj_object_layer(v: &Value) -> Result<ObjectLayer, TiledParseError> {
    let id = v.get("id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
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
            objects.push(parse_tmj_object(obj)?);
        }
    }

    let properties = parse_tmj_properties(v.get("properties"))?;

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

fn parse_tmj_object(v: &Value) -> Result<TiledObject, TiledParseError> {
    let id = v.get("id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let class = v
        .get("type")
        .or_else(|| v.get("class"))
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let x = v.get("x").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let y = v.get("y").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let width = v.get("width").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let height = v.get("height").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let rotation = v.get("rotation").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let visible = v.get("visible").and_then(|x| x.as_bool()).unwrap_or(true);

    let shape = parse_tmj_object_shape(v)?;
    let properties = parse_tmj_properties(v.get("properties"))?;

    Ok(TiledObject {
        id,
        name,
        class,
        x,
        y,
        width,
        height,
        rotation,
        visible,
        shape,
        properties,
    })
}

fn parse_tmj_object_shape(v: &Value) -> Result<ObjectShape, TiledParseError> {
    if let Some(gid) = v.get("gid").and_then(|x| x.as_u64()) {
        return Ok(ObjectShape::Tile { gid: gid as u32 });
    }
    if v.get("ellipse").and_then(|x| x.as_bool()).unwrap_or(false) {
        return Ok(ObjectShape::Ellipse);
    }
    if v.get("point").and_then(|x| x.as_bool()).unwrap_or(false) {
        return Ok(ObjectShape::Point);
    }
    if let Some(pts) = v.get("polygon").and_then(|x| x.as_array()) {
        return Ok(ObjectShape::Polygon {
            points: parse_tmj_point_list(pts)?,
        });
    }
    if let Some(pts) = v.get("polyline").and_then(|x| x.as_array()) {
        return Ok(ObjectShape::Polyline {
            points: parse_tmj_point_list(pts)?,
        });
    }
    Ok(ObjectShape::Rectangle)
}

fn parse_tmj_point_list(arr: &[Value]) -> Result<Vec<[f64; 2]>, TiledParseError> {
    arr.iter()
        .map(|pt| {
            let px = pt.get("x").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let py = pt.get("y").and_then(|x| x.as_f64()).unwrap_or(0.0);
            Ok([px, py])
        })
        .collect()
}

fn parse_tmj_properties(
    v: Option<&Value>,
) -> Result<BTreeMap<String, PropertyValue>, TiledParseError> {
    let mut map = BTreeMap::new();
    let Some(arr) = v.and_then(|x| x.as_array()) else {
        return Ok(map);
    };
    for prop in arr {
        let name = prop
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let ptype = prop
            .get("type")
            .and_then(|x| x.as_str())
            .unwrap_or("string");
        let pval = prop.get("value");
        let value = parse_property_value(ptype, pval)?;
        map.insert(name, value);
    }
    Ok(map)
}

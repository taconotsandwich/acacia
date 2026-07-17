use std::collections::{BTreeMap, HashSet};

use quick_xml::events::Event;
use quick_xml::Reader;

use crate::tiled_object::xml::{
    parse_object, parse_object_empty, parse_properties, read_text_content, skip_element,
};
use crate::tiled_tileset::from_tsx_element;

use super::common::{decode_base64_tile_data, parse_orientation, parse_render_order};
use super::{
    Layer, ObjectLayer, Orientation, PropertyValue, RenderOrder, TileLayer, TiledMap, TiledObject,
    TiledParseError, TilesetRef,
};

// ─── TMX (XML) parser ─────────────────────────────────────────────────────────

/// State machine approach: we stream events from quick-xml and build the map.
pub(super) fn parse_tmx_map(xml: &str) -> Result<TiledMap, TiledParseError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    // We expect the root <map> element first.
    let mut map_opt: Option<TiledMap> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"map" => {
                map_opt = Some(parse_tmx_map_element(&mut reader, e)?);
                break;
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    map_opt.ok_or_else(|| TiledParseError::MissingField("<map> element".to_string()))
}

fn parse_tmx_map_element(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
) -> Result<TiledMap, TiledParseError> {
    let mut version = String::from("1.0");
    let mut orientation = Orientation::Orthogonal;
    let mut render_order = RenderOrder::RightDown;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut tile_width = 0u32;
    let mut tile_height = 0u32;
    let mut infinite = false;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"tiledversion" | b"version" => version = val.into_owned(),
            b"orientation" => orientation = parse_orientation(&val)?,
            b"renderorder" => render_order = parse_render_order(&val)?,
            b"width" => {
                width = val.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "map.width".to_string(),
                    value: val.to_string(),
                })?
            }
            b"height" => {
                height = val.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "map.height".to_string(),
                    value: val.to_string(),
                })?
            }
            b"tilewidth" => {
                tile_width = val.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "map.tilewidth".to_string(),
                    value: val.to_string(),
                })?
            }
            b"tileheight" => {
                tile_height = val.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "map.tileheight".to_string(),
                    value: val.to_string(),
                })?
            }
            b"infinite" => infinite = val == "1",
            _ => {}
        }
    }

    let mut tilesets: Vec<TilesetRef> = Vec::new();
    let mut layers: Vec<Layer> = Vec::new();
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    // Check if it was a self-closing <map />
    // We need to handle the start event already consumed — continue reading children.
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"tileset" => tilesets.push(parse_tmx_tileset_ref(reader, e)?),
                b"layer" => layers.push(Layer::Tile(parse_tmx_tile_layer(reader, e)?)),
                b"objectgroup" => layers.push(Layer::Object(parse_tmx_object_layer(reader, e)?)),
                b"properties" => properties = parse_properties(reader)?,
                b"imagelayer" => {
                    return Err(TiledParseError::Unsupported("imagelayer".to_string()))
                }
                b"group" => return Err(TiledParseError::Unsupported("group".to_string())),
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref e)) => match e.name().as_ref() {
                b"tileset" => tilesets.push(parse_tmx_tileset_ref_empty(e)?),
                b"imagelayer" => {
                    return Err(TiledParseError::Unsupported("imagelayer".to_string()))
                }
                b"group" => return Err(TiledParseError::Unsupported("group".to_string())),
                _ => {}
            },
            Ok(Event::End(ref e)) if e.name().as_ref() == b"map" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    // Pre-Tiled-1.0 maps omit the `id` attribute on layer elements; the parsers
    // default to 0 in that case. Assign unique ids from the next available slot
    // so that subasset keys (e.g. `tiledata/{id}`) never collide.
    assign_missing_layer_ids(&mut layers);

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

fn parse_tmx_tileset_ref_empty(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<TilesetRef, TiledParseError> {
    let mut first_gid = 0u32;
    let mut source_opt: Option<String> = None;

    for attr in e.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"firstgid" => {
                first_gid = val.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "tileset.firstgid".to_string(),
                    value: val.to_string(),
                })?
            }
            b"source" => source_opt = Some(val.into_owned()),
            _ => {}
        }
    }

    if let Some(source) = source_opt {
        Ok(TilesetRef::External { first_gid, source })
    } else {
        Err(TiledParseError::MissingField(
            "tileset source or embedded definition".to_string(),
        ))
    }
}

fn parse_tmx_tileset_ref(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
) -> Result<TilesetRef, TiledParseError> {
    let mut first_gid = 0;
    let mut source = None;

    for attribute in start.attributes() {
        let attribute = attribute?;
        let value = attribute
            .unescape_value()
            .map_err(|error| TiledParseError::Xml(error.to_string()))?;
        match attribute.key.as_ref() {
            b"firstgid" => {
                first_gid = value.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "tileset.firstgid".to_string(),
                    value: value.to_string(),
                })?
            }
            b"source" => source = Some(value.into_owned()),
            _ => {}
        }
    }

    if let Some(source) = source {
        skip_element(reader)?;
        return Ok(TilesetRef::External { first_gid, source });
    }

    Ok(TilesetRef::Embedded {
        first_gid,
        tileset: from_tsx_element(reader, start)?,
    })
}

fn parse_tmx_tile_layer(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
) -> Result<TileLayer, TiledParseError> {
    let mut id = 0u32;
    let mut name = String::new();
    let mut width = 0u32;
    let mut height = 0u32;
    let mut offset_x = 0.0f64;
    let mut offset_y = 0.0f64;
    let mut opacity = 1.0f64;
    let mut visible = true;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"id" => id = val.parse().unwrap_or(0),
            b"name" => name = val.into_owned(),
            b"width" => width = val.parse().unwrap_or(0),
            b"height" => height = val.parse().unwrap_or(0),
            b"offsetx" => offset_x = val.parse().unwrap_or(0.0),
            b"offsety" => offset_y = val.parse().unwrap_or(0.0),
            b"opacity" => opacity = val.parse().unwrap_or(1.0),
            b"visible" => visible = val != "0",
            _ => {}
        }
    }

    let mut data: Vec<u32> = Vec::new();
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"data" => {
                    data = parse_tmx_data(reader, e, width, height)?;
                }
                b"properties" => {
                    properties = parse_properties(reader)?;
                }
                _ => skip_element(reader)?,
            },
            Ok(Event::End(ref e)) if e.name().as_ref() == b"layer" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    let expected = (width as usize) * (height as usize);
    if data.len() != expected {
        return Err(TiledParseError::TileDataLength {
            expected,
            actual: data.len(),
        });
    }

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

fn parse_tmx_data(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
    width: u32,
    height: u32,
) -> Result<Vec<u32>, TiledParseError> {
    let mut encoding = String::new();
    let mut compression = String::new();
    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"encoding" => encoding = val.into_owned(),
            b"compression" => compression = val.into_owned(),
            _ => {}
        }
    }

    let expected = (width as usize) * (height as usize);
    let mut gids = Vec::new();

    match encoding.as_str() {
        "csv" => {
            let content = read_text_content(reader, b"data")?;
            for tok in content.split(',') {
                let t = tok.trim();
                if !t.is_empty() {
                    let g: u32 = t.parse().map_err(|_| TiledParseError::InvalidValue {
                        field: "tile gid".to_string(),
                        value: t.to_string(),
                    })?;
                    gids.push(g);
                }
            }
        }
        "" => {
            // No encoding attribute: the data is either CSV text or a sequence
            // of `<tile gid="N"/>` child elements. Peek at the first non-empty
            // event to decide which path to take.
            gids = parse_tmx_data_unencoded(reader)?;
        }
        "base64" => {
            let content = read_text_content(reader, b"data")?;
            gids = decode_base64_tile_data(content.trim(), "base64", &compression)?;
        }
        enc => {
            return Err(TiledParseError::Unsupported(format!(
                "data encoding: {enc}"
            )))
        }
    }

    if !gids.is_empty() && gids.len() != expected {
        return Err(TiledParseError::TileDataLength {
            expected,
            actual: gids.len(),
        });
    }
    Ok(gids)
}

fn parse_tmx_object_layer(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
) -> Result<ObjectLayer, TiledParseError> {
    let mut id = 0u32;
    let mut name = String::new();
    let mut offset_x = 0.0f64;
    let mut offset_y = 0.0f64;
    let mut opacity = 1.0f64;
    let mut visible = true;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"id" => id = val.parse().unwrap_or(0),
            b"name" => name = val.into_owned(),
            b"offsetx" => offset_x = val.parse().unwrap_or(0.0),
            b"offsety" => offset_y = val.parse().unwrap_or(0.0),
            b"opacity" => opacity = val.parse().unwrap_or(1.0),
            b"visible" => visible = val != "0",
            _ => {}
        }
    }

    let mut objects: Vec<TiledObject> = Vec::new();
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"object" => objects.push(parse_object(reader, e)?),
                b"properties" => properties = parse_properties(reader)?,
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"object" => {
                objects.push(parse_object_empty(e)?)
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"objectgroup" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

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

// ─── Shared helpers ───────────────────────────────────────────────────────────

/// Assign unique ids to any layer whose id is 0 (meaning the `id` attribute
/// was absent — pre-Tiled-1.0 behaviour). The assigned ids are chosen to not
/// collide with any explicit id already present in the list.
fn assign_missing_layer_ids(layers: &mut Vec<Layer>) {
    let explicit_ids: HashSet<u32> = layers
        .iter()
        .map(|l| match l {
            Layer::Tile(tl) => tl.id,
            Layer::Object(ol) => ol.id,
        })
        .filter(|&id| id != 0)
        .collect();

    let mut next_id: u32 = 1;
    for layer in layers.iter_mut() {
        let layer_id = match layer {
            Layer::Tile(tl) => &mut tl.id,
            Layer::Object(ol) => &mut ol.id,
        };
        if *layer_id == 0 {
            while explicit_ids.contains(&next_id) {
                next_id += 1;
            }
            *layer_id = next_id;
            next_id += 1;
        }
    }
}

/// Parse `<data>` content when no encoding attribute is present.
///
/// Tiled can write either:
/// - CSV text: `1,0,2,0,...` (rare — older Tiled used this with no encoding attr)
/// - `<tile gid="N"/>` child elements (the more common no-encoding form)
///
/// This function reads events until `</data>` and decides based on the first
/// significant event: a `Text`/`CData` event with non-whitespace content means
/// CSV; an `Empty`/`Start` event for `<tile>` means XML children.
fn parse_tmx_data_unencoded(reader: &mut Reader<&[u8]>) -> Result<Vec<u32>, TiledParseError> {
    let mut gids: Vec<u32> = Vec::new();
    let mut csv_buf = String::new();
    let mut mode: Option<bool> = None; // Some(true) = csv, Some(false) = xml tiles

    loop {
        match reader.read_event() {
            Ok(Event::Text(e)) => {
                let text = e
                    .decode()
                    .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                if !text.trim().is_empty() {
                    // Non-whitespace text: CSV mode.
                    mode = Some(true);
                    csv_buf.push_str(&text);
                }
            }
            Ok(Event::CData(e)) => {
                let text = e
                    .decode()
                    .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                if !text.trim().is_empty() {
                    mode = Some(true);
                    csv_buf.push_str(&text);
                }
            }
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"tile" => {
                mode = Some(false);
                let mut gid = 0u32;
                for attr in e.attributes() {
                    let attr = attr?;
                    if attr.key.as_ref() == b"gid" {
                        let val = attr
                            .unescape_value()
                            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                        gid = val.parse().unwrap_or(0);
                    }
                }
                gids.push(gid);
            }
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"tile" => {
                mode = Some(false);
                let mut gid = 0u32;
                for attr in e.attributes() {
                    let attr = attr?;
                    if attr.key.as_ref() == b"gid" {
                        let val = attr
                            .unescape_value()
                            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                        gid = val.parse().unwrap_or(0);
                    }
                }
                gids.push(gid);
                skip_element(reader)?;
            }
            Ok(Event::Start(_)) => {
                skip_element(reader)?;
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"data" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    if mode == Some(true) {
        // CSV path: parse the accumulated text.
        gids.clear();
        for tok in csv_buf.split(',') {
            let t = tok.trim();
            if !t.is_empty() {
                let g: u32 = t.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "tile gid".to_string(),
                    value: t.to_string(),
                })?;
                gids.push(g);
            }
        }
    }

    Ok(gids)
}

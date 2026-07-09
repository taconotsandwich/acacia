use std::collections::{BTreeMap, HashSet};

use quick_xml::events::Event;
use quick_xml::Reader;

use super::common::{decode_base64_tile_data, parse_orientation, parse_render_order};
use super::{
    EmbeddedTileset, Layer, ObjectLayer, ObjectShape, Orientation, PropertyValue, RenderOrder,
    TileDef, TileLayer, TiledMap, TiledObject, TiledParseError, TilesetImage, TilesetRef,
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
                b"properties" => properties = parse_tmx_properties(reader)?,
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
    let mut first_gid = 0u32;
    let mut source_opt: Option<String> = None;
    let mut name = String::new();
    let mut tile_width = 0u32;
    let mut tile_height = 0u32;
    let mut tile_count = 0u32;
    let mut columns = 0u32;

    for attr in start.attributes() {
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
            b"name" => name = val.into_owned(),
            b"tilewidth" => {
                tile_width = val.parse().unwrap_or(0);
            }
            b"tileheight" => {
                tile_height = val.parse().unwrap_or(0);
            }
            b"tilecount" => {
                tile_count = val.parse().unwrap_or(0);
            }
            b"columns" => {
                columns = val.parse().unwrap_or(0);
            }
            _ => {}
        }
    }

    if let Some(source) = source_opt {
        // External: skip children
        skip_element(reader)?;
        return Ok(TilesetRef::External { first_gid, source });
    }

    // Embedded tileset — read children
    let mut image_opt: Option<TilesetImage> = None;
    let mut tiles: Vec<TileDef> = Vec::new();
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"image" => {
                    image_opt = Some(parse_tmx_tileset_image(reader, e)?);
                }
                b"tile" => {
                    tiles.push(parse_tmx_tile_def(reader, e)?);
                }
                b"properties" => {
                    properties = parse_tmx_properties(reader)?;
                }
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"image" => {
                image_opt = Some(parse_tmx_tileset_image_attrs(e)?);
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"tileset" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    let image =
        image_opt.ok_or_else(|| TiledParseError::MissingField("tileset.image".to_string()))?;

    // Pre-Tiled-1.0 tilesets may omit `tilecount` and `columns`. Derive them
    // from image dimensions using integer division (partial tiles are ignored,
    // mirroring Tiled's own behaviour).
    if tile_count == 0 && tile_width > 0 && tile_height > 0 && image.width > 0 && image.height > 0 {
        columns = image.width / tile_width;
        tile_count = columns * (image.height / tile_height);
    }

    Ok(TilesetRef::Embedded {
        first_gid,
        tileset: EmbeddedTileset {
            name,
            tile_width,
            tile_height,
            tile_count,
            columns,
            image,
            tiles,
            properties,
        },
    })
}

fn parse_tmx_tileset_image(
    reader: &mut Reader<&[u8]>,
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<TilesetImage, TiledParseError> {
    let image = parse_tmx_tileset_image_attrs(e)?;
    // consume children / end tag
    skip_element(reader)?;
    Ok(image)
}

fn parse_tmx_tileset_image_attrs(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<TilesetImage, TiledParseError> {
    let mut source = String::new();
    let mut width = 0u32;
    let mut height = 0u32;
    for attr in e.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"source" => source = val.into_owned(),
            b"width" => width = val.parse().unwrap_or(0),
            b"height" => height = val.parse().unwrap_or(0),
            _ => {}
        }
    }
    Ok(TilesetImage {
        source,
        width,
        height,
    })
}

fn parse_tmx_tile_def(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
) -> Result<TileDef, TiledParseError> {
    let mut id = 0u32;
    let mut class: Option<String> = None;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"id" => id = val.parse().unwrap_or(0),
            b"type" | b"class" => class = Some(val.into_owned()),
            _ => {}
        }
    }

    let mut collision: Vec<TiledObject> = Vec::new();
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"objectgroup" => {
                    collision.extend(parse_tmx_object_group_objects(reader)?);
                }
                b"properties" => {
                    properties = parse_tmx_properties(reader)?;
                }
                _ => skip_element(reader)?,
            },
            Ok(Event::End(ref e)) if e.name().as_ref() == b"tile" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    Ok(TileDef {
        id,
        class,
        collision,
        properties,
    })
}

fn parse_tmx_object_group_objects(
    reader: &mut Reader<&[u8]>,
) -> Result<Vec<TiledObject>, TiledParseError> {
    let mut objects = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"object" => {
                objects.push(parse_tmx_object(reader, e)?);
            }
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"object" => {
                objects.push(parse_tmx_object_empty(e)?);
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"objectgroup" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }
    Ok(objects)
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
                    properties = parse_tmx_properties(reader)?;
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
                b"object" => objects.push(parse_tmx_object(reader, e)?),
                b"properties" => properties = parse_tmx_properties(reader)?,
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"object" => {
                objects.push(parse_tmx_object_empty(e)?)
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

fn parse_tmx_object_empty(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<TiledObject, TiledParseError> {
    let mut id = 0u32;
    let mut name = String::new();
    let mut class = String::new();
    let mut x = 0.0f64;
    let mut y = 0.0f64;
    let mut width = 0.0f64;
    let mut height = 0.0f64;
    let mut rotation = 0.0f64;
    let mut visible = true;
    let mut gid: Option<u32> = None;

    for attr in e.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"id" => id = val.parse().unwrap_or(0),
            b"name" => name = val.into_owned(),
            b"type" | b"class" => class = val.into_owned(),
            b"x" => x = val.parse().unwrap_or(0.0),
            b"y" => y = val.parse().unwrap_or(0.0),
            b"width" => width = val.parse().unwrap_or(0.0),
            b"height" => height = val.parse().unwrap_or(0.0),
            b"rotation" => rotation = val.parse().unwrap_or(0.0),
            b"visible" => visible = val != "0",
            b"gid" => gid = val.parse().ok(),
            _ => {}
        }
    }

    let shape = if let Some(g) = gid {
        ObjectShape::Tile { gid: g }
    } else {
        ObjectShape::Rectangle
    };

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
        properties: BTreeMap::new(),
    })
}

fn parse_tmx_object(
    reader: &mut Reader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
) -> Result<TiledObject, TiledParseError> {
    let mut id = 0u32;
    let mut name = String::new();
    let mut class = String::new();
    let mut x = 0.0f64;
    let mut y = 0.0f64;
    let mut width = 0.0f64;
    let mut height = 0.0f64;
    let mut rotation = 0.0f64;
    let mut visible = true;
    let mut gid: Option<u32> = None;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"id" => id = val.parse().unwrap_or(0),
            b"name" => name = val.into_owned(),
            b"type" | b"class" => class = val.into_owned(),
            b"x" => x = val.parse().unwrap_or(0.0),
            b"y" => y = val.parse().unwrap_or(0.0),
            b"width" => width = val.parse().unwrap_or(0.0),
            b"height" => height = val.parse().unwrap_or(0.0),
            b"rotation" => rotation = val.parse().unwrap_or(0.0),
            b"visible" => visible = val != "0",
            b"gid" => gid = val.parse().ok(),
            _ => {}
        }
    }

    // Detect shape from children
    let mut shape_override: Option<ObjectShape> = if let Some(g) = gid {
        Some(ObjectShape::Tile { gid: g })
    } else {
        None
    };
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e)) => match e.name().as_ref() {
                b"ellipse" => {
                    if shape_override.is_none() {
                        shape_override = Some(ObjectShape::Ellipse);
                    }
                }
                b"point" => {
                    if shape_override.is_none() {
                        shape_override = Some(ObjectShape::Point);
                    }
                }
                b"polygon" => {
                    if shape_override.is_none() {
                        let pts = parse_tmx_point_attr(e)?;
                        shape_override = Some(ObjectShape::Polygon { points: pts });
                    }
                }
                b"polyline" => {
                    if shape_override.is_none() {
                        let pts = parse_tmx_point_attr(e)?;
                        shape_override = Some(ObjectShape::Polyline { points: pts });
                    }
                }
                _ => {}
            },
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                b"ellipse" => {
                    if shape_override.is_none() {
                        shape_override = Some(ObjectShape::Ellipse);
                    }
                    skip_element(reader)?;
                }
                b"point" => {
                    if shape_override.is_none() {
                        shape_override = Some(ObjectShape::Point);
                    }
                    skip_element(reader)?;
                }
                b"polygon" => {
                    if shape_override.is_none() {
                        let pts = parse_tmx_point_attr(e)?;
                        shape_override = Some(ObjectShape::Polygon { points: pts });
                    }
                    skip_element(reader)?;
                }
                b"polyline" => {
                    if shape_override.is_none() {
                        let pts = parse_tmx_point_attr(e)?;
                        shape_override = Some(ObjectShape::Polyline { points: pts });
                    }
                    skip_element(reader)?;
                }
                b"properties" => {
                    properties = parse_tmx_properties(reader)?;
                }
                _ => skip_element(reader)?,
            },
            Ok(Event::End(ref e)) if e.name().as_ref() == b"object" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

    let shape = shape_override.unwrap_or(ObjectShape::Rectangle);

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

/// Parse `points="x1,y1 x2,y2 ..."` attribute into a vec of `[f64; 2]`.
fn parse_tmx_point_attr(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<Vec<[f64; 2]>, TiledParseError> {
    for attr in e.attributes() {
        let attr = attr?;
        if attr.key.as_ref() == b"points" {
            let val = attr
                .unescape_value()
                .map_err(|e| TiledParseError::Xml(e.to_string()))?;
            return parse_points_str(&val);
        }
    }
    Ok(Vec::new())
}

fn parse_points_str(s: &str) -> Result<Vec<[f64; 2]>, TiledParseError> {
    let mut pts = Vec::new();
    for pair in s.split_whitespace() {
        let mut it = pair.splitn(2, ',');
        let px: f64 =
            it.next()
                .unwrap_or("0")
                .parse()
                .map_err(|_| TiledParseError::InvalidValue {
                    field: "point.x".to_string(),
                    value: pair.to_string(),
                })?;
        let py: f64 =
            it.next()
                .unwrap_or("0")
                .parse()
                .map_err(|_| TiledParseError::InvalidValue {
                    field: "point.y".to_string(),
                    value: pair.to_string(),
                })?;
        pts.push([px, py]);
    }
    Ok(pts)
}

fn parse_tmx_properties(
    reader: &mut Reader<&[u8]>,
) -> Result<BTreeMap<String, PropertyValue>, TiledParseError> {
    let mut map = BTreeMap::new();
    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref e)) if e.name().as_ref() == b"property" => {
                let (k, v) = parse_tmx_property_attrs(e)?;
                map.insert(k, v);
            }
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"property" => {
                // Multiline string value
                let (k, mut v) = parse_tmx_property_attrs(e)?;
                if let PropertyValue::String(_) = &v {
                    let content = read_text_content(reader, b"property")?;
                    v = PropertyValue::String(content.trim().to_string());
                } else {
                    skip_element(reader)?;
                }
                map.insert(k, v);
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"properties" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }
    Ok(map)
}

fn parse_tmx_property_attrs(
    e: &quick_xml::events::BytesStart<'_>,
) -> Result<(String, PropertyValue), TiledParseError> {
    let mut name = String::new();
    let mut ptype = "string".to_string();
    let mut value_str = String::new();

    for attr in e.attributes() {
        let attr = attr?;
        let val = attr
            .unescape_value()
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            b"name" => name = val.into_owned(),
            b"type" => ptype = val.into_owned(),
            b"value" => value_str = val.into_owned(),
            _ => {}
        }
    }

    let pval =
        match ptype.as_str() {
            "string" => PropertyValue::String(value_str),
            "int" => PropertyValue::Int(value_str.parse().map_err(|_| {
                TiledParseError::InvalidValue {
                    field: "property int".to_string(),
                    value: value_str.clone(),
                }
            })?),
            "float" => PropertyValue::Float(value_str.parse().map_err(|_| {
                TiledParseError::InvalidValue {
                    field: "property float".to_string(),
                    value: value_str.clone(),
                }
            })?),
            "bool" => PropertyValue::Bool(value_str == "true"),
            "file" => PropertyValue::File(value_str),
            "color" => PropertyValue::Color(value_str),
            "object" => PropertyValue::Object(value_str.parse().map_err(|_| {
                TiledParseError::InvalidValue {
                    field: "property object".to_string(),
                    value: value_str.clone(),
                }
            })?),
            other => {
                return Err(TiledParseError::InvalidValue {
                    field: "property.type".to_string(),
                    value: other.to_string(),
                })
            }
        };

    Ok((name, pval))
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

/// Read all text content until the closing `end_tag`, consuming any nested
/// elements (not expected in data/text nodes).
fn read_text_content(
    reader: &mut Reader<&[u8]>,
    end_tag: &[u8],
) -> Result<String, TiledParseError> {
    let mut buf = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Text(e)) => {
                let text = e
                    .decode()
                    .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                buf.push_str(&text);
            }
            Ok(Event::CData(e)) => {
                let text = e
                    .decode()
                    .map_err(|e| TiledParseError::Xml(e.to_string()))?;
                buf.push_str(&text);
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == end_tag => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }
    Ok(buf)
}

/// Skip all events until the matching closing tag for the currently-open
/// element. Call after reading a `Start` event you want to discard.
fn skip_element(reader: &mut Reader<&[u8]>) -> Result<(), TiledParseError> {
    let mut depth = 1usize;
    loop {
        match reader.read_event() {
            Ok(Event::Start(_)) => depth += 1,
            Ok(Event::End(_)) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }
    Ok(())
}

use std::collections::BTreeMap;

use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

use crate::tiled_object::xml::{parse_object, parse_object_empty, parse_properties, read_text_content, skip_element};
use crate::tiled_tileset::from_tsx_element;

use super::common::{
    decode_base64_tile_data, parse_orientation, parse_render_order, parse_stagger_axis, parse_stagger_index,
    parse_tiled_color, validate_v1_version,
};
use super::{
    Layer, ObjectLayer, Orientation, PropertyValue, RenderOrder, TileLayer, TiledMap, TiledObject, TiledParseError,
    TilesetRef,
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
            Ok(Event::Start(ref e)) if e.name().as_ref() == "map" => {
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
    let mut version = None;
    let mut orientation = Orientation::Orthogonal;
    let mut render_order = RenderOrder::RightDown;
    let mut width = None;
    let mut height = None;
    let mut tile_width = None;
    let mut tile_height = None;
    let mut stagger_axis = TilemapStaggerAxis::Y;
    let mut stagger_index = TilemapStaggerIndex::Odd;
    let mut hex_side_length = 0;
    let mut infinite = false;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            "version" => version = Some(val.into_owned()),
            "orientation" => orientation = parse_orientation(&val)?,
            "renderorder" => render_order = parse_render_order(&val)?,
            "width" => width = Some(parse_u32("map.width", &val)?),
            "height" => height = Some(parse_u32("map.height", &val)?),
            "tilewidth" => tile_width = Some(parse_u32("map.tilewidth", &val)?),
            "tileheight" => tile_height = Some(parse_u32("map.tileheight", &val)?),
            "staggeraxis" => stagger_axis = parse_stagger_axis(&val)?,
            "staggerindex" => stagger_index = parse_stagger_index(&val)?,
            "hexsidelength" => hex_side_length = parse_u32("map.hexsidelength", &val)?,
            "infinite" => infinite = parse_xml_bool("map.infinite", &val)?,
            _ => {}
        }
    }
    let version = version.ok_or_else(|| TiledParseError::MissingField("map.version".to_string()))?;
    validate_v1_version("map.version", &version)?;
    let width = width.ok_or_else(|| TiledParseError::MissingField("map.width".to_string()))?;
    let height = height.ok_or_else(|| TiledParseError::MissingField("map.height".to_string()))?;
    let tile_width = tile_width.ok_or_else(|| TiledParseError::MissingField("map.tilewidth".to_string()))?;
    let tile_height = tile_height.ok_or_else(|| TiledParseError::MissingField("map.tileheight".to_string()))?;

    let mut tilesets: Vec<TilesetRef> = Vec::new();
    let mut layers: Vec<Layer> = Vec::new();
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    // Check if it was a self-closing <map />
    // We need to handle the start event already consumed — continue reading children.
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                "tileset" => tilesets.push(parse_tmx_tileset_ref(reader, e)?),
                "layer" => layers.push(Layer::Tile(parse_tmx_tile_layer(reader, e)?)),
                "objectgroup" => layers.push(Layer::Object(parse_tmx_object_layer(reader, e)?)),
                "properties" => properties = parse_properties(reader)?,
                "imagelayer" => return Err(TiledParseError::Unsupported("imagelayer".to_string())),
                "group" => return Err(TiledParseError::Unsupported("group".to_string())),
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref e)) => match e.name().as_ref() {
                "tileset" => tilesets.push(parse_tmx_tileset_ref_empty(e)?),
                "imagelayer" => return Err(TiledParseError::Unsupported("imagelayer".to_string())),
                "group" => return Err(TiledParseError::Unsupported("group".to_string())),
                _ => {}
            },
            Ok(Event::End(ref e)) if e.name().as_ref() == "map" => break,
            Ok(Event::Eof) => break,
            Err(err) => return Err(TiledParseError::Xml(err.to_string())),
            _ => {}
        }
    }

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

fn parse_tmx_tileset_ref_empty(e: &quick_xml::events::BytesStart<'_>) -> Result<TilesetRef, TiledParseError> {
    let mut first_gid = None;
    let mut source_opt: Option<String> = None;

    for attr in e.attributes() {
        let attr = attr?;
        let val = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            "firstgid" => first_gid = Some(parse_u32("tileset.firstgid", &val)?),
            "source" => source_opt = Some(val.into_owned()),
            _ => {}
        }
    }

    let first_gid = first_gid.ok_or_else(|| TiledParseError::MissingField("tileset.firstgid".to_string()))?;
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
    let mut first_gid = None;
    let mut source = None;

    for attribute in start.attributes() {
        let attribute = attribute?;
        let value = attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|error| TiledParseError::Xml(error.to_string()))?;
        match attribute.key.as_ref() {
            "firstgid" => first_gid = Some(parse_u32("tileset.firstgid", &value)?),
            "source" => source = Some(value.into_owned()),
            _ => {}
        }
    }

    let first_gid = first_gid.ok_or_else(|| TiledParseError::MissingField("tileset.firstgid".to_string()))?;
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
    let mut id = None;
    let mut name = String::new();
    let mut width = None;
    let mut height = None;
    let mut offset_x = 0.0f64;
    let mut offset_y = 0.0f64;
    let mut opacity = 1.0f64;
    let mut visible = true;
    let mut tint_color = None;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            "id" => {
                id = Some(val.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "layer.id".to_string(),
                    value: val.to_string(),
                })?)
            }
            "name" => name = val.into_owned(),
            "tintcolor" => tint_color = Some(parse_tiled_color("layer.tintcolor", &val)?),
            "width" => width = Some(parse_u32("layer.width", &val)?),
            "height" => height = Some(parse_u32("layer.height", &val)?),
            "offsetx" => offset_x = parse_f64("layer.offsetx", &val)?,
            "offsety" => offset_y = parse_f64("layer.offsety", &val)?,
            "opacity" => opacity = parse_f64("layer.opacity", &val)?,
            "visible" => visible = parse_xml_bool("layer.visible", &val)?,
            _ => {}
        }
    }
    let id = id.ok_or_else(|| TiledParseError::MissingField("layer.id".to_string()))?;
    let width = width.ok_or_else(|| TiledParseError::MissingField("layer.width".to_string()))?;
    let height = height.ok_or_else(|| TiledParseError::MissingField("layer.height".to_string()))?;

    let mut data: Vec<u32> = Vec::new();
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                "data" => {
                    data = parse_tmx_data(reader, e, width, height)?;
                }
                "properties" => {
                    properties = parse_properties(reader)?;
                }
                _ => skip_element(reader)?,
            },
            Ok(Event::End(ref e)) if e.name().as_ref() == "layer" => break,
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
        tint_color,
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
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            "encoding" => encoding = val.into_owned(),
            "compression" => compression = val.into_owned(),
            _ => {}
        }
    }

    let expected = (width as usize) * (height as usize);
    let mut gids = Vec::new();

    match encoding.as_str() {
        "csv" => {
            let content = read_text_content(reader, "data")?;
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
        "" => return Err(TiledParseError::MissingField("layer.encoding".to_string())),
        "base64" => {
            let content = read_text_content(reader, "data")?;
            gids = decode_base64_tile_data(content.trim(), "base64", &compression)?;
        }
        enc => {
            return Err(TiledParseError::Unsupported(format!("data encoding: {enc}")));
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
    let mut id = None;
    let mut name = String::new();
    let mut offset_x = 0.0f64;
    let mut offset_y = 0.0f64;
    let mut opacity = 1.0f64;
    let mut visible = true;

    for attr in start.attributes() {
        let attr = attr?;
        let val = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|e| TiledParseError::Xml(e.to_string()))?;
        match attr.key.as_ref() {
            "id" => {
                id = Some(val.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "layer.id".to_string(),
                    value: val.to_string(),
                })?)
            }
            "name" => name = val.into_owned(),
            "offsetx" => offset_x = parse_f64("layer.offsetx", &val)?,
            "offsety" => offset_y = parse_f64("layer.offsety", &val)?,
            "opacity" => opacity = parse_f64("layer.opacity", &val)?,
            "visible" => visible = parse_xml_bool("layer.visible", &val)?,
            _ => {}
        }
    }
    let id = id.ok_or_else(|| TiledParseError::MissingField("layer.id".to_string()))?;

    let mut objects: Vec<TiledObject> = Vec::new();
    let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => match e.name().as_ref() {
                "object" => objects.push(parse_object(reader, e)?),
                "properties" => properties = parse_properties(reader)?,
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref e)) if e.name().as_ref() == "object" => objects.push(parse_object_empty(e)?),
            Ok(Event::End(ref e)) if e.name().as_ref() == "objectgroup" => break,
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

fn parse_u32(field: &str, value: &str) -> Result<u32, TiledParseError> {
    value.parse().map_err(|_| TiledParseError::InvalidValue {
        field: field.to_string(),
        value: value.to_string(),
    })
}

fn parse_f64(field: &str, value: &str) -> Result<f64, TiledParseError> {
    value.parse().map_err(|_| TiledParseError::InvalidValue {
        field: field.to_string(),
        value: value.to_string(),
    })
}

fn parse_xml_bool(field: &str, value: &str) -> Result<bool, TiledParseError> {
    match value {
        "0" | "false" => Ok(false),
        "1" | "true" => Ok(true),
        _ => Err(TiledParseError::InvalidValue {
            field: field.to_string(),
            value: value.to_string(),
        }),
    }
}

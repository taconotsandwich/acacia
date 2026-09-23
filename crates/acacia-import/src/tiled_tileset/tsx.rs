use std::collections::BTreeMap;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use super::{
    image_collection_error, normalize_grid, validate_v1_version, TileAnimationFrame, TileDef,
    TiledTileset, TilesetImage,
};
use crate::tiled_map::TiledParseError;
use crate::tiled_object::xml::{parse_object_group_objects, parse_properties, skip_element};
use crate::tiled_object::PropertyValue;

pub(super) fn parse_str(xml: &str) -> Result<TiledTileset, TiledParseError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref start)) if start.name().as_ref() == b"tileset" => {
                let mut tileset = parse_attributes(start, true)?;
                return parse_element_contents(&mut reader, &mut tileset);
            }
            Ok(Event::Empty(ref start)) if start.name().as_ref() == b"tileset" => {
                let mut tileset = parse_attributes(start, true)?;
                return finish(&mut tileset, None, Vec::new(), BTreeMap::new());
            }
            Ok(Event::Eof) => {
                return Err(TiledParseError::MissingField(
                    "<tileset> element".to_string(),
                ))
            }
            Err(error) => return Err(TiledParseError::Xml(error.to_string())),
            _ => {}
        }
    }
}

pub(super) fn parse_element(
    reader: &mut Reader<&[u8]>,
    start: &BytesStart<'_>,
) -> Result<TiledTileset, TiledParseError> {
    let mut tileset = parse_attributes(start, false)?;
    parse_element_contents(reader, &mut tileset)
}

fn parse_element_contents(
    reader: &mut Reader<&[u8]>,
    tileset: &mut TiledTileset,
) -> Result<TiledTileset, TiledParseError> {
    let mut image = None;
    let mut tiles = Vec::new();
    let mut properties = BTreeMap::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref element)) => match element.name().as_ref() {
                b"image" => {
                    image = Some(parse_image_attributes(element)?);
                    skip_element(reader)?;
                }
                b"tile" => tiles.push(parse_tile(reader, element)?),
                b"properties" => properties = parse_properties(reader)?,
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref element)) => match element.name().as_ref() {
                b"image" => image = Some(parse_image_attributes(element)?),
                b"tile" => tiles.push(parse_empty_tile(element)?),
                _ => {}
            },
            Ok(Event::End(ref element)) if element.name().as_ref() == b"tileset" => break,
            Ok(Event::Eof) => {
                return Err(TiledParseError::Xml(
                    "unexpected end of file inside <tileset>".to_string(),
                ))
            }
            Err(error) => return Err(TiledParseError::Xml(error.to_string())),
            _ => {}
        }
    }

    finish(tileset, image, tiles, properties)
}

fn parse_attributes(
    start: &BytesStart<'_>,
    require_version: bool,
) -> Result<TiledTileset, TiledParseError> {
    let mut version = None;
    let mut name = String::new();
    let mut tile_width = 0;
    let mut tile_height = 0;
    let mut tile_count = 0;
    let mut columns = 0;
    let mut spacing = 0;
    let mut margin = 0;

    for attribute in start.attributes() {
        let attribute = attribute?;
        let value = attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|error| TiledParseError::Xml(error.to_string()))?;
        match attribute.key.as_ref() {
            b"version" => version = Some(value.into_owned()),
            b"name" => name = value.into_owned(),
            b"tilewidth" => tile_width = parse_u32("tileset.tilewidth", &value)?,
            b"tileheight" => tile_height = parse_u32("tileset.tileheight", &value)?,
            b"tilecount" => tile_count = parse_u32("tileset.tilecount", &value)?,
            b"columns" => columns = parse_u32("tileset.columns", &value)?,
            b"spacing" => spacing = parse_u32("tileset.spacing", &value)?,
            b"margin" => margin = parse_u32("tileset.margin", &value)?,
            _ => {}
        }
    }

    if require_version {
        let version =
            version.ok_or_else(|| TiledParseError::MissingField("tileset.version".to_string()))?;
        validate_v1_version("tileset.version", &version)?;
    }

    Ok(TiledTileset {
        name,
        tile_width,
        tile_height,
        tile_count,
        columns,
        spacing,
        margin,
        image: TilesetImage {
            source: String::new(),
            width: 0,
            height: 0,
        },
        tiles: Vec::new(),
        properties: BTreeMap::new(),
    })
}

fn finish(
    tileset: &mut TiledTileset,
    image: Option<TilesetImage>,
    tiles: Vec<TileDef>,
    properties: BTreeMap<String, PropertyValue>,
) -> Result<TiledTileset, TiledParseError> {
    let image = image.ok_or_else(|| {
        if tiles.is_empty() {
            TiledParseError::MissingField("tileset.image".to_string())
        } else {
            image_collection_error()
        }
    })?;
    if image.source.is_empty() {
        return Err(TiledParseError::MissingField(
            "tileset.image source".to_string(),
        ));
    }

    tileset.image = image;
    tileset.tiles = tiles;
    tileset.properties = properties;
    normalize_grid(tileset)?;
    Ok(tileset.clone())
}

fn parse_image_attributes(start: &BytesStart<'_>) -> Result<TilesetImage, TiledParseError> {
    let mut source = String::new();
    let mut width = 0;
    let mut height = 0;

    for attribute in start.attributes() {
        let attribute = attribute?;
        let value = attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|error| TiledParseError::Xml(error.to_string()))?;
        match attribute.key.as_ref() {
            b"source" => source = value.into_owned(),
            b"width" => width = parse_u32("tileset.image.width", &value)?,
            b"height" => height = parse_u32("tileset.image.height", &value)?,
            _ => {}
        }
    }

    Ok(TilesetImage {
        source,
        width,
        height,
    })
}

fn parse_empty_tile(start: &BytesStart<'_>) -> Result<TileDef, TiledParseError> {
    let (id, class) = parse_tile_attributes(start)?;
    Ok(TileDef {
        id,
        class,
        collision: Vec::new(),
        properties: BTreeMap::new(),
        animation: Vec::new(),
    })
}

fn parse_tile(
    reader: &mut Reader<&[u8]>,
    start: &BytesStart<'_>,
) -> Result<TileDef, TiledParseError> {
    let (id, class) = parse_tile_attributes(start)?;
    let mut collision = Vec::new();
    let mut properties = BTreeMap::new();
    let mut animation = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref element)) => match element.name().as_ref() {
                b"objectgroup" => collision.extend(parse_object_group_objects(reader)?),
                b"properties" => properties = parse_properties(reader)?,
                b"animation" => animation = parse_animation(reader)?,
                b"image" => return Err(image_collection_error()),
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref element)) if element.name().as_ref() == b"image" => {
                return Err(image_collection_error())
            }
            Ok(Event::End(ref element)) if element.name().as_ref() == b"tile" => break,
            Ok(Event::Eof) => {
                return Err(TiledParseError::Xml(
                    "unexpected end of file inside <tile>".to_string(),
                ))
            }
            Err(error) => return Err(TiledParseError::Xml(error.to_string())),
            _ => {}
        }
    }

    Ok(TileDef {
        id,
        class,
        collision,
        properties,
        animation,
    })
}

fn parse_animation(reader: &mut Reader<&[u8]>) -> Result<Vec<TileAnimationFrame>, TiledParseError> {
    let mut frames = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref element)) if element.name().as_ref() == b"frame" => {
                frames.push(parse_frame(element)?);
            }
            Ok(Event::Start(ref element)) => {
                if element.name().as_ref() == b"frame" {
                    frames.push(parse_frame(element)?);
                }
                skip_element(reader)?;
            }
            Ok(Event::End(ref element)) if element.name().as_ref() == b"animation" => break,
            Ok(Event::Eof) => {
                return Err(TiledParseError::Xml(
                    "unexpected end of file inside <animation>".to_string(),
                ))
            }
            Err(error) => return Err(TiledParseError::Xml(error.to_string())),
            _ => {}
        }
    }

    Ok(frames)
}

fn parse_frame(start: &BytesStart<'_>) -> Result<TileAnimationFrame, TiledParseError> {
    let mut tile_id = None;
    let mut duration_ms = None;

    for attribute in start.attributes() {
        let attribute = attribute?;
        let value = attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|error| TiledParseError::Xml(error.to_string()))?;
        match attribute.key.as_ref() {
            b"tileid" => tile_id = Some(parse_u32("tile.animation.frame.tileid", &value)?),
            b"duration" => duration_ms = Some(parse_u32("tile.animation.frame.duration", &value)?),
            _ => {}
        }
    }

    Ok(TileAnimationFrame {
        tile_id: tile_id.ok_or_else(|| {
            TiledParseError::MissingField("tile.animation.frame.tileid".to_string())
        })?,
        duration_ms: duration_ms.ok_or_else(|| {
            TiledParseError::MissingField("tile.animation.frame.duration".to_string())
        })?,
    })
}

fn parse_tile_attributes(start: &BytesStart<'_>) -> Result<(u32, Option<String>), TiledParseError> {
    let mut id = 0;
    let mut class = None;

    for attribute in start.attributes() {
        let attribute = attribute?;
        let value = attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|error| TiledParseError::Xml(error.to_string()))?;
        match attribute.key.as_ref() {
            b"id" => id = parse_u32("tile.id", &value)?,
            b"class" => class = Some(value.into_owned()),
            b"type" => {
                return Err(TiledParseError::InvalidValue {
                    field: "tile.type".to_string(),
                    value: value.to_string(),
                })
            }
            _ => {}
        }
    }

    Ok((id, class))
}

fn parse_u32(field: &str, value: &str) -> Result<u32, TiledParseError> {
    value.parse().map_err(|_| TiledParseError::InvalidValue {
        field: field.to_string(),
        value: value.to_string(),
    })
}

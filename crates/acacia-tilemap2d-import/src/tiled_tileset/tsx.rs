use std::collections::BTreeMap;

use acacia_core::Color32;
use acacia_tilemap_core::AutoTileTransforms;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use super::{
    TileAnimationFrame, TileDef, TiledTileset, TiledWangColor, TiledWangSet, TiledWangTile, TilesetImage,
    default_probability, image_collection_error, normalize_grid, parse_probability, parse_wang_mode,
    validate_v1_version, validate_wang_set_structure,
};
use crate::tiled_map::{TiledParseError, parse_tiled_color};
use crate::tiled_object::PropertyValue;
use crate::tiled_object::xml::{parse_object_group_objects, parse_properties, skip_element};

pub(super) fn parse_str(xml: &str) -> Result<TiledTileset, TiledParseError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref start)) if start.name().as_ref() == "tileset" => {
                let mut tileset = parse_attributes(start, true)?;
                return parse_element_contents(&mut reader, &mut tileset);
            }
            Ok(Event::Empty(ref start)) if start.name().as_ref() == "tileset" => {
                let mut tileset = parse_attributes(start, true)?;
                return finish(&mut tileset, None, Vec::new(), BTreeMap::new());
            }
            Ok(Event::Eof) => {
                return Err(TiledParseError::MissingField("<tileset> element".to_string()));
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
    let mut transformations = AutoTileTransforms::default();
    let mut wang_sets = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref element)) => match element.name().as_ref() {
                "image" => {
                    image = Some(parse_image_attributes(element)?);
                    skip_element(reader)?;
                }
                "tile" => tiles.push(parse_tile(reader, element)?),
                "properties" => properties = parse_properties(reader)?,
                "transformations" => {
                    transformations = parse_transformations(element)?;
                    skip_element(reader)?;
                }
                "wangsets" => wang_sets = parse_wang_sets(reader)?,
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref element)) => match element.name().as_ref() {
                "image" => image = Some(parse_image_attributes(element)?),
                "tile" => tiles.push(parse_empty_tile(element)?),
                "transformations" => transformations = parse_transformations(element)?,
                _ => {}
            },
            Ok(Event::End(ref element)) if element.name().as_ref() == "tileset" => break,
            Ok(Event::Eof) => {
                return Err(TiledParseError::Xml(
                    "unexpected end of file inside <tileset>".to_string(),
                ));
            }
            Err(error) => return Err(TiledParseError::Xml(error.to_string())),
            _ => {}
        }
    }

    tileset.transformations = transformations;
    tileset.wang_sets = wang_sets;
    finish(tileset, image, tiles, properties)
}

fn parse_attributes(start: &BytesStart<'_>, require_version: bool) -> Result<TiledTileset, TiledParseError> {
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
            "version" => version = Some(value.into_owned()),
            "name" => name = value.into_owned(),
            "tilewidth" => tile_width = parse_u32("tileset.tilewidth", &value)?,
            "tileheight" => tile_height = parse_u32("tileset.tileheight", &value)?,
            "tilecount" => tile_count = parse_u32("tileset.tilecount", &value)?,
            "columns" => columns = parse_u32("tileset.columns", &value)?,
            "spacing" => spacing = parse_u32("tileset.spacing", &value)?,
            "margin" => margin = parse_u32("tileset.margin", &value)?,
            _ => {}
        }
    }

    if require_version {
        let version = version.ok_or_else(|| TiledParseError::MissingField("tileset.version".to_string()))?;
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
        transformations: AutoTileTransforms::default(),
        wang_sets: Vec::new(),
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
        return Err(TiledParseError::MissingField("tileset.image source".to_string()));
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
            "source" => source = value.into_owned(),
            "width" => width = parse_u32("tileset.image.width", &value)?,
            "height" => height = parse_u32("tileset.image.height", &value)?,
            _ => {}
        }
    }

    Ok(TilesetImage { source, width, height })
}

fn parse_empty_tile(start: &BytesStart<'_>) -> Result<TileDef, TiledParseError> {
    let (id, class, probability) = parse_tile_attributes(start)?;
    Ok(TileDef {
        id,
        class,
        collision: Vec::new(),
        properties: BTreeMap::new(),
        animation: Vec::new(),
        probability,
    })
}

fn parse_tile(reader: &mut Reader<&[u8]>, start: &BytesStart<'_>) -> Result<TileDef, TiledParseError> {
    let (id, class, probability) = parse_tile_attributes(start)?;
    let mut collision = Vec::new();
    let mut properties = BTreeMap::new();
    let mut animation = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref element)) => match element.name().as_ref() {
                "objectgroup" => collision.extend(parse_object_group_objects(reader)?),
                "properties" => properties = parse_properties(reader)?,
                "animation" => animation = parse_animation(reader)?,
                "image" => return Err(image_collection_error()),
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref element)) if element.name().as_ref() == "image" => {
                return Err(image_collection_error());
            }
            Ok(Event::End(ref element)) if element.name().as_ref() == "tile" => break,
            Ok(Event::Eof) => {
                return Err(TiledParseError::Xml("unexpected end of file inside <tile>".to_string()));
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
        probability,
    })
}

fn parse_animation(reader: &mut Reader<&[u8]>) -> Result<Vec<TileAnimationFrame>, TiledParseError> {
    let mut frames = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Empty(ref element)) if element.name().as_ref() == "frame" => {
                frames.push(parse_frame(element)?);
            }
            Ok(Event::Start(ref element)) => {
                if element.name().as_ref() == "frame" {
                    frames.push(parse_frame(element)?);
                }
                skip_element(reader)?;
            }
            Ok(Event::End(ref element)) if element.name().as_ref() == "animation" => break,
            Ok(Event::Eof) => {
                return Err(TiledParseError::Xml(
                    "unexpected end of file inside <animation>".to_string(),
                ));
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
            "tileid" => tile_id = Some(parse_u32("tile.animation.frame.tileid", &value)?),
            "duration" => duration_ms = Some(parse_u32("tile.animation.frame.duration", &value)?),
            _ => {}
        }
    }

    Ok(TileAnimationFrame {
        tile_id: tile_id.ok_or_else(|| TiledParseError::MissingField("tile.animation.frame.tileid".to_string()))?,
        duration_ms: duration_ms
            .ok_or_else(|| TiledParseError::MissingField("tile.animation.frame.duration".to_string()))?,
    })
}

fn parse_tile_attributes(start: &BytesStart<'_>) -> Result<(u32, Option<String>, f32), TiledParseError> {
    let mut id = 0;
    let mut class = None;
    let mut probability = default_probability();

    for attribute in start.attributes() {
        let attribute = attribute?;
        let value = attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|error| TiledParseError::Xml(error.to_string()))?;
        match attribute.key.as_ref() {
            "id" => id = parse_u32("tile.id", &value)?,
            "class" => class = Some(value.into_owned()),
            "probability" => {
                let raw: f64 = value.parse().map_err(|_| TiledParseError::InvalidValue {
                    field: "tile.probability".to_string(),
                    value: value.to_string(),
                })?;
                probability = parse_probability(raw)?;
            }
            "type" => {
                return Err(TiledParseError::InvalidValue {
                    field: "tile.type".to_string(),
                    value: value.to_string(),
                });
            }
            _ => {}
        }
    }

    Ok((id, class, probability))
}

fn parse_transformations(start: &BytesStart<'_>) -> Result<AutoTileTransforms, TiledParseError> {
    let mut transforms = AutoTileTransforms::default();
    for attribute in start.attributes() {
        let attribute = attribute?;
        let value = attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|error| TiledParseError::Xml(error.to_string()))?;
        match attribute.key.as_ref() {
            "hflip" => transforms.flip_horizontal = parse_xml_bool("transformations.hflip", &value)?,
            "vflip" => transforms.flip_vertical = parse_xml_bool("transformations.vflip", &value)?,
            "rotate" => transforms.rotate = parse_xml_bool("transformations.rotate", &value)?,
            "preferuntransformed" => {
                transforms.prefer_untransformed = parse_xml_bool("transformations.preferuntransformed", &value)?;
            }
            _ => {}
        }
    }
    Ok(transforms)
}

fn parse_wang_sets(reader: &mut Reader<&[u8]>) -> Result<Vec<TiledWangSet>, TiledParseError> {
    let mut sets = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref element)) => match element.name().as_ref() {
                "wangset" => sets.push(parse_wang_set(reader, element)?),
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref element)) if element.name().as_ref() == "wangset" => {
                let set = parse_wang_set_attributes(element)?;
                validate_wang_set_structure(&set)?;
                sets.push(set);
            }
            Ok(Event::End(ref element)) if element.name().as_ref() == "wangsets" => break,
            Ok(Event::Eof) => {
                return Err(TiledParseError::Xml(
                    "unexpected end of file inside <wangsets>".to_string(),
                ));
            }
            Err(error) => return Err(TiledParseError::Xml(error.to_string())),
            _ => {}
        }
    }
    Ok(sets)
}

fn parse_wang_set(reader: &mut Reader<&[u8]>, start: &BytesStart<'_>) -> Result<TiledWangSet, TiledParseError> {
    let mut set = parse_wang_set_attributes(start)?;
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref element)) => match element.name().as_ref() {
                "wangcolor" => {
                    set.colors.push(parse_wang_color(element)?);
                    skip_element(reader)?;
                }
                "wangtile" => {
                    set.tiles.push(parse_wang_tile(element)?);
                    skip_element(reader)?;
                }
                _ => skip_element(reader)?,
            },
            Ok(Event::Empty(ref element)) => match element.name().as_ref() {
                "wangcolor" => set.colors.push(parse_wang_color(element)?),
                "wangtile" => set.tiles.push(parse_wang_tile(element)?),
                _ => {}
            },
            Ok(Event::End(ref element)) if element.name().as_ref() == "wangset" => break,
            Ok(Event::Eof) => {
                return Err(TiledParseError::Xml(
                    "unexpected end of file inside <wangset>".to_string(),
                ));
            }
            Err(error) => return Err(TiledParseError::Xml(error.to_string())),
            _ => {}
        }
    }
    validate_wang_set_structure(&set)?;
    Ok(set)
}

fn parse_wang_set_attributes(start: &BytesStart<'_>) -> Result<TiledWangSet, TiledParseError> {
    let mut name = String::new();
    let mut mode = None;
    for attribute in start.attributes() {
        let attribute = attribute?;
        let value = attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|error| TiledParseError::Xml(error.to_string()))?;
        match attribute.key.as_ref() {
            "name" => name = value.into_owned(),
            "type" => mode = Some(parse_wang_mode(&value)?),
            _ => {}
        }
    }
    let mode = mode.ok_or_else(|| TiledParseError::MissingField("wangset.type".to_string()))?;
    Ok(TiledWangSet {
        name,
        mode,
        colors: Vec::new(),
        tiles: Vec::new(),
    })
}

fn parse_wang_color(start: &BytesStart<'_>) -> Result<TiledWangColor, TiledParseError> {
    let mut name = String::new();
    let mut color = Color32::new(255, 255, 255, 255);
    for attribute in start.attributes() {
        let attribute = attribute?;
        let value = attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|error| TiledParseError::Xml(error.to_string()))?;
        match attribute.key.as_ref() {
            "name" => name = value.into_owned(),
            "color" if !value.is_empty() => color = parse_tiled_color("wangcolor.color", &value)?,
            _ => {}
        }
    }
    Ok(TiledWangColor { name, color })
}

fn parse_wang_tile(start: &BytesStart<'_>) -> Result<TiledWangTile, TiledParseError> {
    let mut tile_id = None;
    let mut wang_id = None;
    for attribute in start.attributes() {
        let attribute = attribute?;
        let value = attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|error| TiledParseError::Xml(error.to_string()))?;
        match attribute.key.as_ref() {
            "tileid" => tile_id = Some(parse_u32("wangtile.tileid", &value)?),
            "wangid" => wang_id = Some(parse_wang_id_csv(&value)?),
            _ => {}
        }
    }
    Ok(TiledWangTile {
        tile_id: tile_id.ok_or_else(|| TiledParseError::MissingField("wangtile.tileid".to_string()))?,
        wang_id: wang_id.ok_or_else(|| TiledParseError::MissingField("wangtile.wangid".to_string()))?,
    })
}

fn parse_wang_id_csv(value: &str) -> Result<[u8; 8], TiledParseError> {
    let parts: Vec<&str> = value.split(',').collect();
    if parts.len() != 8 {
        return Err(TiledParseError::InvalidValue {
            field: "wangtile.wangid".to_string(),
            value: value.to_string(),
        });
    }
    let mut out = [0_u8; 8];
    for (slot, part) in parts.iter().enumerate() {
        out[slot] = part.trim().parse().map_err(|_| TiledParseError::InvalidValue {
            field: "wangtile.wangid".to_string(),
            value: value.to_string(),
        })?;
    }
    Ok(out)
}

fn parse_xml_bool(field: &str, value: &str) -> Result<bool, TiledParseError> {
    match value {
        "1" | "true" => Ok(true),
        "0" | "false" => Ok(false),
        other => Err(TiledParseError::InvalidValue {
            field: field.to_string(),
            value: other.to_string(),
        }),
    }
}

fn parse_u32(field: &str, value: &str) -> Result<u32, TiledParseError> {
    value.parse().map_err(|_| TiledParseError::InvalidValue {
        field: field.to_string(),
        value: value.to_string(),
    })
}

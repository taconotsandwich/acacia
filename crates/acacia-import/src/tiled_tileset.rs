use std::collections::BTreeMap;

use quick_xml::events::BytesStart;
use quick_xml::Reader;
use serde_json::Value;

use crate::tiled_map::TiledParseError;
use crate::tiled_object::{PropertyValue, TiledObject};

#[derive(Debug, Clone, PartialEq)]
pub struct TiledTileset {
    pub name: String,
    pub tile_width: u32,
    pub tile_height: u32,
    pub tile_count: u32,
    pub columns: u32,
    pub image: TilesetImage,
    pub tiles: Vec<TileDef>,
    pub properties: BTreeMap<String, PropertyValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TilesetImage {
    pub source: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TileDef {
    pub id: u32,
    pub class: Option<String>,
    pub collision: Vec<TiledObject>,
    pub properties: BTreeMap<String, PropertyValue>,
}

pub fn from_str(source: &str) -> Result<TiledTileset, TiledParseError> {
    let trimmed = source.trim_start();
    if trimmed.starts_with('{') {
        from_tsj_str(source)
    } else if trimmed.starts_with('<') {
        from_tsx_str(source)
    } else {
        Err(TiledParseError::UnknownFormat)
    }
}

pub fn from_tsj_str(json: &str) -> Result<TiledTileset, TiledParseError> {
    let value: Value = serde_json::from_str(json)?;
    from_tsj_value(&value)
}

pub fn from_tsx_str(xml: &str) -> Result<TiledTileset, TiledParseError> {
    tsx::parse_str(xml)
}

pub(crate) fn from_tsj_value(value: &Value) -> Result<TiledTileset, TiledParseError> {
    tsj::parse_value(value)
}

pub(crate) fn from_tsx_element(
    reader: &mut Reader<&[u8]>,
    start: &BytesStart<'_>,
) -> Result<TiledTileset, TiledParseError> {
    tsx::parse_element(reader, start)
}

pub(super) fn normalize_grid(tileset: &mut TiledTileset) -> Result<(), TiledParseError> {
    if tileset.tile_width == 0 {
        return Err(TiledParseError::InvalidValue {
            field: "tileset.tilewidth".to_string(),
            value: "0".to_string(),
        });
    }
    if tileset.tile_height == 0 {
        return Err(TiledParseError::InvalidValue {
            field: "tileset.tileheight".to_string(),
            value: "0".to_string(),
        });
    }

    if tileset.columns == 0 && tileset.image.width > 0 {
        tileset.columns = tileset.image.width / tileset.tile_width;
    }
    if tileset.tile_count == 0 && tileset.columns > 0 && tileset.image.height > 0 {
        tileset.tile_count = tileset.columns * (tileset.image.height / tileset.tile_height);
    }
    if tileset.tile_count > 0 && tileset.columns == 0 {
        return Err(TiledParseError::InvalidValue {
            field: "tileset.columns".to_string(),
            value: "0".to_string(),
        });
    }

    Ok(())
}

pub(super) fn image_collection_error() -> TiledParseError {
    TiledParseError::Unsupported(
        "image-collection tilesets are not supported; use one top-level tileset image".to_string(),
    )
}

mod tsj;
mod tsx;

#[cfg(test)]
mod tests;

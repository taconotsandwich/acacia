use std::collections::BTreeMap;

use acacia_core::Color32;
use acacia_tilemap_core::{AutoTileMode, AutoTileTransforms, DEFAULT_AUTO_TILE_WEIGHT, MAX_AUTO_TILE_TERRAINS};
use quick_xml::Reader;
use quick_xml::events::BytesStart;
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
    pub spacing: u32,
    pub margin: u32,
    pub image: TilesetImage,
    pub tiles: Vec<TileDef>,
    pub properties: BTreeMap<String, PropertyValue>,
    pub transformations: AutoTileTransforms,
    pub wang_sets: Vec<TiledWangSet>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TiledWangSet {
    pub name: String,
    pub mode: AutoTileMode,
    pub colors: Vec<TiledWangColor>,
    pub tiles: Vec<TiledWangTile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TiledWangColor {
    pub name: String,
    pub color: Color32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TiledWangTile {
    pub tile_id: u32,
    /// Tiled's 8-entry clockwise `wangid`: `[Top, TopRight, Right,
    /// BottomRight, Bottom, BottomLeft, Left, TopLeft]`, 1-based (`0` = none).
    pub wang_id: [u8; 8],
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
    pub animation: Vec<TileAnimationFrame>,
    /// Tile random-selection probability (default `1.0`).
    pub probability: f32,
}

/// One `<frame>` of a tile animation, in Tiled's units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileAnimationFrame {
    /// Local id, within the same tileset, of the tile the frame shows.
    pub tile_id: u32,
    /// How long the frame shows, in milliseconds.
    pub duration_ms: u32,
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
    tsj::parse_value(&value, true)
}

pub fn from_tsx_str(xml: &str) -> Result<TiledTileset, TiledParseError> {
    tsx::parse_str(xml)
}

pub(crate) fn from_tsj_value(value: &Value) -> Result<TiledTileset, TiledParseError> {
    tsj::parse_value(value, false)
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
        tileset.columns = cells_that_fit(tileset.image.width, tileset.tile_width, tileset.spacing, tileset.margin);
    }
    if tileset.tile_count == 0 && tileset.columns > 0 && tileset.image.height > 0 {
        let rows = cells_that_fit(
            tileset.image.height,
            tileset.tile_height,
            tileset.spacing,
            tileset.margin,
        );
        tileset.tile_count = tileset
            .columns
            .checked_mul(rows)
            .ok_or_else(|| TiledParseError::InvalidValue {
                field: "tileset.tilecount".to_string(),
                value: "grid dimensions overflow u32".to_string(),
            })?;
    }
    if tileset.tile_count > 0 && tileset.columns == 0 {
        return Err(TiledParseError::InvalidValue {
            field: "tileset.columns".to_string(),
            value: "0".to_string(),
        });
    }

    Ok(())
}

pub(crate) fn resolve_image_dimensions(
    tileset: &TiledTileset,
    decoded_width: u32,
    decoded_height: u32,
) -> Result<TiledTileset, TiledParseError> {
    let mut resolved = tileset.clone();
    if resolved.image.width == 0 {
        resolved.image.width = decoded_width;
    }
    if resolved.image.height == 0 {
        resolved.image.height = decoded_height;
    }
    normalize_grid(&mut resolved)?;
    validate_rects_fit(&resolved, decoded_width, decoded_height)?;
    validate_animations(&resolved)?;
    validate_wang_sets(&resolved)?;
    Ok(resolved)
}

fn cells_that_fit(extent: u32, tile: u32, spacing: u32, margin: u32) -> u32 {
    let extent = u64::from(extent);
    let tile = u64::from(tile);
    let spacing = u64::from(spacing);
    let margins = u64::from(margin) * 2;
    if extent < margins + tile {
        return 0;
    }
    ((extent - margins + spacing) / (tile + spacing)) as u32
}

fn validate_rects_fit(tileset: &TiledTileset, image_width: u32, image_height: u32) -> Result<(), TiledParseError> {
    if tileset.tile_count == 0 {
        return Ok(());
    }

    let last_id = u64::from(tileset.tile_count - 1);
    let columns = u64::from(tileset.columns);
    let column = last_id.min(columns - 1);
    let row = last_id / columns;
    let pitch_x = u64::from(tileset.tile_width) + u64::from(tileset.spacing);
    let pitch_y = u64::from(tileset.tile_height) + u64::from(tileset.spacing);
    let right = u64::from(tileset.margin) + column * pitch_x + u64::from(tileset.tile_width);
    let bottom = u64::from(tileset.margin) + row * pitch_y + u64::from(tileset.tile_height);
    if right > u64::from(image_width) || bottom > u64::from(image_height) {
        return Err(TiledParseError::InvalidValue {
            field: "tileset image grid".to_string(),
            value: format!("tile rect reaches ({right}, {bottom}) outside decoded image {image_width}x{image_height}"),
        });
    }
    Ok(())
}

/// Reject animation frames that could never play: every frame must show a
/// tile of this tileset, for at least one millisecond. Runs once the decoded
/// image has fixed the tile count.
fn validate_animations(tileset: &TiledTileset) -> Result<(), TiledParseError> {
    for tile in &tileset.tiles {
        for (index, frame) in tile.animation.iter().enumerate() {
            if frame.tile_id >= tileset.tile_count {
                return Err(TiledParseError::InvalidValue {
                    field: "tile.animation.frame.tileid".to_string(),
                    value: format!(
                        "tileset '{}' has {} tiles, but tile {} frame {index} shows tile {}",
                        tileset.name, tileset.tile_count, tile.id, frame.tile_id
                    ),
                });
            }
            if frame.duration_ms == 0 {
                return Err(TiledParseError::InvalidValue {
                    field: "tile.animation.frame.duration".to_string(),
                    value: format!("tileset '{}' tile {} frame {index} lasts 0 ms", tileset.name, tile.id),
                });
            }
        }
    }
    Ok(())
}

pub(super) fn default_probability() -> f32 {
    DEFAULT_AUTO_TILE_WEIGHT
}

pub(super) fn parse_probability(raw: f64) -> Result<f32, TiledParseError> {
    let value = raw as f32;
    if !value.is_finite() || value <= 0.0 {
        return Err(TiledParseError::InvalidValue {
            field: "tile.probability".to_string(),
            value: raw.to_string(),
        });
    }
    Ok(value)
}

pub(super) fn parse_wang_mode(raw: &str) -> Result<AutoTileMode, TiledParseError> {
    match raw {
        "corner" => Ok(AutoTileMode::Corners),
        "edge" => Ok(AutoTileMode::Sides),
        "mixed" => Ok(AutoTileMode::CornersAndSides),
        other => Err(TiledParseError::InvalidValue {
            field: "wangset.type".to_string(),
            value: other.to_string(),
        }),
    }
}

pub(super) fn validate_wang_set_structure(set: &TiledWangSet) -> Result<(), TiledParseError> {
    if set.colors.len() > MAX_AUTO_TILE_TERRAINS {
        return Err(TiledParseError::InvalidValue {
            field: "wangset.colors".to_string(),
            value: format!(
                "wangset '{}' defines {} colors, exceeding the maximum of {MAX_AUTO_TILE_TERRAINS}",
                set.name,
                set.colors.len()
            ),
        });
    }
    let color_count = set.colors.len();
    for tile in &set.tiles {
        for (slot, &raw) in tile.wang_id.iter().enumerate() {
            if raw as usize > color_count {
                return Err(TiledParseError::InvalidValue {
                    field: "wangtile.wangid".to_string(),
                    value: format!(
                        "wangset '{}' tile {} slot {slot} color {raw} exceeds {color_count}",
                        set.name, tile.tile_id
                    ),
                });
            }
            if raw != 0 {
                let unused = match set.mode {
                    AutoTileMode::Corners => slot % 2 == 0,
                    AutoTileMode::Sides => slot % 2 == 1,
                    AutoTileMode::CornersAndSides => false,
                    _ => false,
                };
                if unused {
                    return Err(TiledParseError::InvalidValue {
                        field: "wangtile.wangid".to_string(),
                        value: format!(
                            "wangset '{}' ({:?}) tile {} sets unused slot {slot}",
                            set.name, set.mode, tile.tile_id
                        ),
                    });
                }
            }
        }
    }
    Ok(())
}

fn validate_wang_sets(tileset: &TiledTileset) -> Result<(), TiledParseError> {
    for set in &tileset.wang_sets {
        validate_wang_set_structure(set)?;
        for tile in &set.tiles {
            if tile.tile_id >= tileset.tile_count {
                return Err(TiledParseError::InvalidValue {
                    field: "wangtile.tileid".to_string(),
                    value: format!(
                        "tileset '{}' has {} tiles, but wangset '{}' references tile {}",
                        tileset.name, tileset.tile_count, set.name, tile.tile_id
                    ),
                });
            }
        }
    }
    Ok(())
}

pub(super) fn image_collection_error() -> TiledParseError {
    TiledParseError::Unsupported(
        "image-collection tilesets are not supported; use one top-level tileset image".to_string(),
    )
}

pub(super) fn validate_v1_version(field: &str, version: &str) -> Result<(), TiledParseError> {
    let major = version
        .split('.')
        .next()
        .and_then(|component| component.parse::<u32>().ok());
    if major == Some(1) {
        Ok(())
    } else {
        Err(TiledParseError::InvalidValue {
            field: field.to_string(),
            value: version.to_string(),
        })
    }
}

mod tsj;
mod tsx;

#[cfg(test)]
#[path = "tests/tiled_tileset/mod.rs"]
mod tests;

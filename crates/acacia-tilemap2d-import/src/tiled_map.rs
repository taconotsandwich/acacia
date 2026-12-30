/// Pure parser for Tiled map editor `.tmx` (XML) and `.tmj` (JSON) formats.
///
/// Produces an in-memory [`TiledMap`] AST. No asset emission, no `.node`
/// writing, or import-pipeline integration; the emitter owns those steps.
///
/// Group layers and image layers are unsupported by the v1 parser:
/// - Image layers: returns [`TiledParseError::Unsupported`] with `"imagelayer"`.
/// - Group layers: returns [`TiledParseError::Unsupported`] with `"group"`.
use std::collections::BTreeMap;

use acacia_core::Color32;
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};

pub use crate::tiled_object::{ObjectShape, PropertyValue, TiledObject};
use crate::tiled_tileset::TiledTileset;
pub(crate) use common::parse_tiled_color;

// ─── Public AST types ────────────────────────────────────────────────────────

/// The in-memory representation of a parsed Tiled map (`.tmx` or `.tmj`).
#[derive(Debug, Clone, PartialEq)]
pub struct TiledMap {
    pub version: String,
    pub orientation: Orientation,
    pub render_order: RenderOrder,
    pub width: u32,
    pub height: u32,
    pub tile_width: u32,
    pub tile_height: u32,
    /// `staggeraxis`: which lines a staggered or hexagonal map shifts;
    /// Tiled's default `y` when absent.
    pub stagger_axis: TilemapStaggerAxis,
    /// `staggerindex`: whether the odd or the even lines shift; Tiled's
    /// default `odd` when absent.
    pub stagger_index: TilemapStaggerIndex,
    /// `hexsidelength`: a hexagon's flat side in pixels along the stagger
    /// axis; zero when absent.
    pub hex_side_length: u32,
    pub infinite: bool,
    pub tilesets: Vec<TilesetRef>,
    pub layers: Vec<Layer>,
    pub properties: BTreeMap<String, PropertyValue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Orthogonal,
    Isometric,
    Staggered,
    Hexagonal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderOrder {
    RightDown,
    RightUp,
    LeftDown,
    LeftUp,
}

/// A tileset can be external (referenced by file path) or embedded inline.
#[derive(Debug, Clone, PartialEq)]
pub enum TilesetRef {
    External { first_gid: u32, source: String },
    Embedded { first_gid: u32, tileset: TiledTileset },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Layer {
    Tile(TileLayer),
    Object(ObjectLayer),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TileLayer {
    pub id: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub offset_x: f64,
    pub offset_y: f64,
    pub opacity: f64,
    pub visible: bool,
    /// The layer's `tintcolor`, which every tile's color multiplies by;
    /// `None` when the layer has none.
    pub tint_color: Option<Color32>,
    /// Row-major tile gids (`0` = empty). Flip bits (high bits 28–31) are
    /// preserved as-is; consumers strip them if not needed.
    pub data: Vec<u32>,
    pub properties: BTreeMap<String, PropertyValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObjectLayer {
    pub id: u32,
    pub name: String,
    pub offset_x: f64,
    pub offset_y: f64,
    pub opacity: f64,
    pub visible: bool,
    pub objects: Vec<TiledObject>,
    pub properties: BTreeMap<String, PropertyValue>,
}

// ─── Error type ──────────────────────────────────────────────────────────────

#[derive(Debug, thiserror::Error)]
pub enum TiledParseError {
    #[error("unknown or empty Tiled map format")]
    UnknownFormat,
    #[error("XML parse error: {0}")]
    Xml(String),
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("base64 decode error: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("zlib/gzip decode error: {0}")]
    Compression(String),
    #[error("zstd decode error: {0}")]
    Zstd(#[source] std::io::Error),
    #[error("unsupported feature: {0}")]
    Unsupported(String),
    #[error("invalid value for {field}: {value}")]
    InvalidValue { field: String, value: String },
    #[error("tile layer data length mismatch: width*height = {expected}, got {actual}")]
    TileDataLength { expected: usize, actual: usize },
    #[error("missing required field: {0}")]
    MissingField(String),
}

impl From<quick_xml::Error> for TiledParseError {
    fn from(err: quick_xml::Error) -> Self {
        TiledParseError::Xml(err.to_string())
    }
}

impl From<quick_xml::events::attributes::AttrError> for TiledParseError {
    fn from(err: quick_xml::events::attributes::AttrError) -> Self {
        TiledParseError::Xml(err.to_string())
    }
}

// ─── Public entry points ─────────────────────────────────────────────────────

/// Detect format by content and dispatch. TMJ starts with `{` (possibly after
/// whitespace); TMX starts with `<` or `<?xml`. Anything else returns
/// [`TiledParseError::UnknownFormat`].
pub fn from_str(s: &str) -> Result<TiledMap, TiledParseError> {
    let trimmed = s.trim_start();
    if trimmed.starts_with('{') {
        from_tmj_str(s)
    } else if trimmed.starts_with('<') {
        from_tmx_str(s)
    } else {
        Err(TiledParseError::UnknownFormat)
    }
}

/// Parse a Tiled JSON map (`.tmj`).
pub fn from_tmj_str(json: &str) -> Result<TiledMap, TiledParseError> {
    tmj::parse_tmj_str(json)
}

/// Parse a Tiled XML map (`.tmx`).
pub fn from_tmx_str(xml: &str) -> Result<TiledMap, TiledParseError> {
    tmx::parse_tmx_map(xml)
}

mod common;
mod tmj;
mod tmx;

#[cfg(test)]
#[path = "tests/tiled_map/mod.rs"]
mod tests;

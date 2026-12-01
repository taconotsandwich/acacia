//! Tileset asset types.
//!
//! A [`Tileset`] is a runtime asset that references a packed `TextureAtlas`
//! and carries per-tile definitions: a UV rect within the atlas, an optional
//! collision shape, a free-form properties table, and an optional animation
//! frame list. The on-disk counterpart
//! [`StoredTileset`] is what [`crate::loader::TilesetLoader`] deserialises
//! from a baked binary `.acaciadata` record.
//!
//! These types follow the same pattern as `Sprite` / `TextureAtlas` in
//! `acacia-render2d`: the runtime form holds a typed [`Handle`] and `glam`
//! vector types, while the stored form holds raw `AssetId` and `[f32; 2]`
//! arrays so the binary representation remains stable and portable.

use acacia_core::Aabb2D;
use std::collections::HashMap;

use acacia_core::{Asset, AssetId, Resource};
use acacia_loader::{AssetServer, Handle};
use acacia_render2d::TextureAtlas;
use glam::{UVec2, Vec2};
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

// ---------------------------------------------------------------------------
// Runtime types (no serde — these hold Handle<T>)
// ---------------------------------------------------------------------------

/// Resolve a tilemap's tileset handle to the one that actually carries data.
pub fn canonical_tileset_handle(server: Option<&AssetServer>, handle: &Handle<Tileset>) -> Handle<Tileset> {
    // A handle that already carries loaded data (baked into a node file, or set
    // up directly in tests) is authoritative. Only a bare runtime handle whose
    // payload lives in the server's canonical table needs server resolution.
    if handle.get().is_some() {
        return handle.clone();
    }
    match server {
        Some(server) => server
            .get_handle::<Tileset>(handle.id())
            .unwrap_or_else(|| server.load::<Tileset>(handle.id())),
        None => handle.clone(),
    }
}

/// Per-tile collision shape baked into a [`Tileset`].
///
/// `Full` covers the entire tile cell with the tile's grid AABB. `Shape`
/// carries an arbitrary convex polygon in tile-local pixel coordinates
/// (origin at the tile rect's `min`, +Y up to match the project-wide
/// convention).
#[derive(Debug, Clone, PartialEq)]
pub enum TileCollision {
    /// The whole tile cell is solid.
    Full,
    /// Custom convex polygon in tile-local pixel coordinates.
    Shape(Vec<Vec2>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TileNavigation {
    pub area: u8,
    pub shape: TileNavigationShape,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TileNavigationShape {
    Full,
    Polygons(Vec<Vec<Vec2>>),
}

/// Per-tile definition within a [`Tileset`].
#[derive(Debug, Clone)]
pub struct TileDef {
    /// UV rect within the atlas, in pixel coordinates.
    pub sprite_rect: Aabb2D,
    /// Anchor point in pixels from the sprite rect's top-left corner
    /// (image space: +X right, +Y down). The renderer places this pixel on
    /// the cell's centre point, letting a tile's drawn quad be larger than
    /// the grid cell (tall iso walls, trees). `None` anchors at the sprite
    /// rect's centre, which reproduces uniform cell-sized rendering when
    /// the rect matches `tile_size`.
    pub anchor: Option<Vec2>,
    /// Optional collision shape. Tiles with `None` have no collision.
    pub collision: Option<TileCollision>,
    pub navigation: Option<TileNavigation>,
    /// Free-form per-tile properties from the importer (e.g.
    /// `"walkable": true`, `"damage": 5`).
    pub properties: HashMap<String, acacia_binary::Value>,
    /// Frames the tile cycles through, drawing each frame's tile image in
    /// turn; empty for a static tile. Only the drawn image changes: the tile
    /// keeps its own collision and properties.
    pub animation: Vec<TileAnimationFrame>,
}

impl TileDef {
    /// Minimal tile definition: just a UV rect, no collision, no properties,
    /// no animation. Intended for tests and code that builds tilesets
    /// directly.
    pub fn from_rect(sprite_rect: Aabb2D) -> Self {
        Self {
            sprite_rect,
            anchor: None,
            collision: None,
            navigation: None,
            properties: HashMap::new(),
            animation: Vec::new(),
        }
    }
}

/// Runtime tileset asset: handle to the packed atlas, tile grid size in
/// pixels, and a list of [`TileDef`] entries indexed by tile id.
#[derive(Debug, Clone)]
pub struct Tileset {
    pub atlas: Handle<TextureAtlas>,
    pub tile_size: UVec2,
    pub tiles: Vec<TileDef>,
}

impl Tileset {
    /// Look up a tile definition by id. Returns `None` if the id is out of
    /// range.
    pub fn tile(&self, id: u32) -> Option<&TileDef> {
        self.tiles.get(id as usize)
    }
}

impl Resource for Tileset {}
impl Asset for Tileset {
    const TYPE_NAME: &'static str = "acacia.tilemap.tileset";
}

// ---------------------------------------------------------------------------
// Stored types — serializable, hold AssetId references
// ---------------------------------------------------------------------------

/// On-disk representation of [`TileCollision`].
///
/// Serialized form:
/// ```toml
/// collision = { kind = "full" }
/// # or
/// collision = { kind = "shape", points = [[0.0, 0.0], [16.0, 0.0], [16.0, 16.0]] }
/// ```
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StoredTileCollision {
    Full,
    Shape { points: Vec<[f32; 2]> },
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StoredTileNavigation {
    Full {
        #[serde(default)]
        area: u8,
    },
    Polygons {
        polygons: Vec<Vec<[f32; 2]>>,
        #[serde(default)]
        area: u8,
    },
}

/// One frame of a tile animation: the tile of the same tileset whose image
/// the frame draws, and for how long. Plain data, so [`TileDef::animation`]
/// and [`StoredTileDef::animation`] share it.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct TileAnimationFrame {
    /// Local id, within the same tileset, of the tile drawn for this frame.
    pub tile_id: u32,
    /// How long the frame shows, in seconds. Finite and above zero.
    pub duration_secs: f32,
}

/// On-disk representation of a [`TileDef`].
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct StoredTileDef {
    pub sprite_rect: Aabb2D,
    /// Anchor pixel from the sprite rect's top-left (+Y down); see
    /// [`TileDef::anchor`]. `None` means centred.
    pub anchor: Option<[f32; 2]>,
    pub collision: Option<StoredTileCollision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigation: Option<StoredTileNavigation>,
    pub properties: HashMap<String, acacia_binary::Value>,
    /// See [`TileDef::animation`]. Omitted when empty, so static tiles keep
    /// their existing encoding.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub animation: Vec<TileAnimationFrame>,
}

/// On-disk representation of a [`Tileset`].
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct StoredTileset {
    pub atlas: AssetId,
    pub tile_size: [u32; 2],
    pub tiles: Vec<StoredTileDef>,
}

#[cfg(test)]
#[path = "tests/tileset/mod.rs"]
mod tests;

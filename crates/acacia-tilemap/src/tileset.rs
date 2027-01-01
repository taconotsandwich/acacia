//! Tileset2D asset types.
//!
//! A [`Tileset2D`] is a runtime asset that references a packed `TextureAtlas`
//! and carries per-tile definitions: a UV rect within the atlas, an optional
//! collision shape, a free-form properties table, and an optional animation
//! frame list. The on-disk counterpart
//! [`StoredTileset2D`] is what [`crate::loader::Tileset2DLoader`] deserialises
//! from a baked binary `.acaciadata` record.
//!
//! These types follow the same pattern as `Sprite` / `TextureAtlas` in
//! `acacia-render2d`: the runtime form holds a typed [`Handle`] and `glam`
//! vector types, while the stored form holds raw `AssetId` and `[f32; 2]`
//! arrays so the binary representation remains stable and portable.

use acacia_core::engine::{script_size, unsigned_size};
use std::collections::HashMap;

use acacia_core::{Asset, AssetId, AssetRef, Rect, Resource, Vector2Int};
#[cfg(feature = "render")]
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_node::NodeAsset;
use acacia_render2d::TextureAtlas;
use acacia_tilemap_core::{AutoTile, AutoTileSet, StoredAutoTile, StoredAutoTileSet};
use glam::{UVec2, Vec2};
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

// ---------------------------------------------------------------------------
// Runtime types (no serde — these hold Handle<T>)
// ---------------------------------------------------------------------------

/// Per-tile collision shape baked into a [`Tileset2D`].
///
/// `Full` covers the entire tile cell with the tile's grid AABB. `Shape`
/// carries an arbitrary convex polygon in tile-local pixel coordinates
/// (origin at the tile rect's `min`, +Y up to match the project-wide
/// convention).
#[derive(Debug, Clone, PartialEq)]
pub enum TileCollision2D {
    /// The whole tile cell is solid.
    Full,
    /// Custom convex polygon in tile-local pixel coordinates.
    Shape(Vec<Vec2>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TileNavigation2D {
    pub area: u8,
    pub shape: TileNavigationShape2D,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TileNavigationShape2D {
    Full,
    Polygons(Vec<Vec<Vec2>>),
}

/// Per-tile 2D lighting occluder baked into a [`Tileset2D`].
///
/// `SameAsCollision` derives shadow geometry from [`TileDef2D::collision`] so
/// solid walls are authored once (producing no occluder when `collision` is
/// `None`). `Polygons` supplies one or more closed polygons in tile-local pixel
/// coordinates (origin at the tile rect's min corner, +Y up), transformed by
/// each cell's flip flags.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum TileOccluder2D {
    /// Reuse this tile's collision shape.
    SameAsCollision,
    /// Custom closed polygons in tile-local pixel coordinates.
    Polygons(Vec<Vec<Vec2>>),
}

/// Per-tile definition within a [`Tileset2D`].
#[derive(Debug, Clone)]
pub struct TileDef2D {
    /// UV rect within the atlas, in pixel coordinates.
    pub sprite_rect: Rect,
    /// Anchor point in pixels from the sprite rect's top-left corner
    /// (image space: +X right, +Y down). The renderer places this pixel on
    /// the cell's centre point, letting a tile's drawn quad be larger than
    /// the grid cell (tall iso walls, trees). `None` anchors at the sprite
    /// rect's centre, which reproduces uniform cell-sized rendering when
    /// the rect matches `tile_size`.
    pub anchor: Option<Vec2>,
    /// Optional collision shape. Tiles with `None` have no collision.
    pub collision: Option<TileCollision2D>,
    pub navigation: Option<TileNavigation2D>,
    /// Optional 2D shadow occluder. Tiles with `None` cast no 2D shadows.
    pub occluder: Option<TileOccluder2D>,
    /// Free-form per-tile properties from the importer (e.g.
    /// `"walkable": true`, `"damage": 5`).
    pub properties: HashMap<String, acacia_binary::Value>,
    /// Frames the tile cycles through, drawing each frame's tile image in
    /// turn; empty for a static tile. Only the drawn image changes: the tile
    /// keeps its own collision and properties.
    pub animation: Vec<TileAnimationFrame>,
    /// Optional auto-tile set membership, peering bits, and random weight.
    pub auto_tile: Option<AutoTile>,
    /// A node asset the tilemap spawns once for every cell holding the
    /// tile, as a child of the tilemap with its root at the cell's centre
    /// and turned by the cell's flips. The asset has exactly one root. The
    /// instance goes when the cell's tile changes. An asset that is not a
    /// node asset is refused when the tilemap spawns it, with one error,
    /// and its cells hold no instance.
    pub scene: Option<AssetRef<NodeAsset>>,
    /// Whether the tile draws its sprite. A scene tile whose scene brings
    /// its own visuals turns this off; collision, navigation and occluders
    /// do not depend on it.
    pub draw: bool,
}

impl TileDef2D {
    /// Minimal tile definition: just a UV rect, no collision, no properties,
    /// no animation, no auto-tile metadata. Intended for tests and code that
    /// builds tilesets directly.
    pub fn from_rect(sprite_rect: Rect) -> Self {
        Self {
            sprite_rect,
            anchor: None,
            collision: None,
            navigation: None,
            occluder: None,
            properties: HashMap::new(),
            animation: Vec::new(),
            auto_tile: None,
            scene: None,
            draw: true,
        }
    }
}

/// Runtime tileset asset: handle to the packed atlas, tile grid size in
/// pixels, and a list of [`TileDef2D`] entries indexed by tile id.
#[derive(Debug, Clone)]
pub struct Tileset2D {
    pub(crate) atlas: Handle<TextureAtlas>,
    pub(crate) normal_atlas_id: Option<AssetId>,
    #[cfg(feature = "render")]
    pub(crate) normal_atlas: Option<Handle<Texture>>,
    pub(crate) tile_size: UVec2,
    pub(crate) tiles: Vec<TileDef2D>,
    pub(crate) auto_tile_sets: Vec<AutoTileSet>,
}

impl Tileset2D {
    pub fn tile_size(&self) -> Vector2Int {
        script_size(self.tile_size.to_array())
    }

    pub fn set_tile_size(&mut self, tile_size: Vector2Int) {
        self.tile_size = unsigned_size(tile_size).into();
    }

    pub fn with_tile_size(mut self, tile_size: Vector2Int) -> Self {
        self.tile_size = unsigned_size(tile_size).into();
        self
    }

    /// Look up a tile definition by id. Returns `None` if the id is out of
    /// range.
    pub(crate) fn tile_by_id(&self, id: u32) -> Option<&TileDef2D> {
        self.tiles.get(id as usize)
    }
}

impl Resource for Tileset2D {}
impl Asset for Tileset2D {
    const TYPE_NAME: &'static str = "acacia.tilemap.tileset";
}

// ---------------------------------------------------------------------------
// Stored types — serializable, hold AssetId references
// ---------------------------------------------------------------------------

/// On-disk representation of [`TileCollision2D`].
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
pub enum StoredTileCollision2D {
    Full,
    Shape { points: Vec<[f32; 2]> },
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StoredTileNavigation2D {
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

/// On-disk representation of [`TileOccluder2D`].
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StoredTileOccluder2D {
    SameAsCollision {},
    Polygons { polygons: Vec<Vec<[f32; 2]>> },
}

/// One frame of a tile animation: the tile of the same tileset whose image
/// the frame draws, and for how long. Plain data, so [`TileDef2D::animation`]
/// and [`StoredTileDef2D::animation`] share it.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct TileAnimationFrame {
    /// Local id, within the same tileset, of the tile drawn for this frame.
    pub tile_id: u32,
    /// How long the frame shows, in seconds. Finite and above zero.
    pub duration_secs: f32,
}

/// On-disk representation of a [`TileDef2D`].
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct StoredTileDef2D {
    pub sprite_rect: Rect,
    /// Anchor pixel from the sprite rect's top-left (+Y down); see
    /// [`TileDef2D::anchor`]. `None` means centred.
    pub anchor: Option<[f32; 2]>,
    pub collision: Option<StoredTileCollision2D>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigation: Option<StoredTileNavigation2D>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occluder: Option<StoredTileOccluder2D>,
    pub properties: HashMap<String, acacia_binary::Value>,
    /// See [`TileDef2D::animation`]. Omitted when empty, so static tiles keep
    /// their existing encoding.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub animation: Vec<TileAnimationFrame>,
    /// Optional auto-tile peering metadata. Omitted when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_tile: Option<StoredAutoTile>,
    /// See [`TileDef2D::scene`]. Omitted when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<AssetId>,
    /// See [`TileDef2D::draw`]. Omitted when true.
    #[serde(default = "default_draw_true", skip_serializing_if = "is_true")]
    pub draw: bool,
}

fn default_draw_true() -> bool {
    true
}

#[cfg(any(feature = "authoring", test))]
fn is_true(value: &bool) -> bool {
    *value
}

/// On-disk representation of a [`Tileset2D`].
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct StoredTileset2D {
    pub atlas: AssetId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_atlas: Option<AssetId>,
    pub tile_size: [u32; 2],
    pub tiles: Vec<StoredTileDef2D>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_tile_sets: Vec<StoredAutoTileSet>,
}

#[cfg(test)]
#[path = "tests/tileset/mod.rs"]
mod tests;

//! The `Tileset3D` asset: the mesh tiles a [`Tilemap3D`](super::Tilemap3D)
//! places.
//!
//! The source is a typed `.acaciadata` TOML file:
//!
//! ```toml
//! type = "acacia.tilemap.tileset3d"
//!
//! [[tiles]]
//! id = 0                          # stable and unique
//! name = "Floor"
//! preview = "<texture id>"        # optional
//! collision = "box"               # none | box | mesh (default box)
//! box = { center = [0.0, 0.0, 0.0], size = [1.0, 1.0, 1.0] }  # optional
//! collision_mesh = "<mesh id>"    # optional, for "mesh"
//! navigation = "collision"        # none | collision | mesh (default collision)
//! navigation_area = 0             # optional
//! shadow_casting_mode = "On"      # Off | On | TwoSided | ShadowsOnly (default On)
//!
//! [[tiles.parts]]                 # one draw per part
//! mesh = "<mesh id>"
//! material = "<material id>"
//! translation = [0.0, 0.0, 0.0]
//! rotation = [0.0, 0.0, 0.0, 1.0]
//! scale = [1.0, 1.0, 1.0]
//!
//! [tiles.properties]
//! walkable = true
//! ```
//!
//! The import bakes every asset reference to its id. [`StoredTileset3D`] is
//! the baked form; [`Tileset3DLoader`](super::Tileset3DLoader) validates it
//! into a [`Tileset3D`].

use std::collections::HashMap;

use acacia_core::{Asset, AssetId, AssetRef, Resource, ShadowCastingMode};
use acacia_node::NodeAsset;
use acacia_tilemap_core::{AutoTile, AutoTileSet, StoredAutoTile, StoredAutoTileSet};
use glam::{Affine3A, Vec3};
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

/// One draw of a tile: a mesh, its material and where it sits in the cell.
#[derive(Debug, Clone, PartialEq)]
pub struct TilePart3D {
    pub mesh: AssetId,
    pub material: AssetId,
    /// The part's transform in tile space, applied before the cell placement.
    pub transform: Affine3A,
}

/// A collision box in tile space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileBox3D {
    pub center: Vec3,
    pub size: Vec3,
}

/// What a tile collides with.
#[derive(Debug, Clone, PartialEq)]
pub enum TileCollision3D {
    /// The tile has no collision.
    None,
    /// A box; `None` is the union of the parts' bounds.
    Box(Option<TileBox3D>),
    /// A triangle mesh; `None` uses the parts' meshes.
    Mesh(Option<AssetId>),
}

/// Where a tile's navigation surface comes from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "snake_case")]
pub enum TileNavigationSource3D {
    /// The tile adds no navigation surface.
    None,
    /// The tile's collision shape.
    #[default]
    Collision,
    /// The tile's render meshes.
    Mesh,
}

/// One tile of a [`Tileset3D`].
#[derive(Debug, Clone, PartialEq)]
pub struct TileDef3D {
    /// The stable id cells refer to.
    pub id: u32,
    pub name: String,
    /// The palette image; `AssetId::NIL` when the tile has none.
    pub preview: AssetId,
    /// The meshes the tile draws: at least one, unless the tile has a
    /// [`scene`](Self::scene).
    pub parts: Vec<TilePart3D>,
    pub collision: TileCollision3D,
    pub navigation: TileNavigationSource3D,
    /// The navigation area the tile's surface takes, overriding the default.
    pub navigation_area: Option<u8>,
    pub shadow_casting_mode: ShadowCastingMode,
    /// Free-form per-tile values, as on 2D tiles.
    pub properties: HashMap<String, acacia_binary::Value>,
    /// Optional auto-tile set membership, peering bits, and random weight.
    pub auto_tile: Option<AutoTile>,
    /// A node asset the tilemap spawns once for every cell holding the
    /// tile, as a child of the tilemap placed as the tile's parts are:
    /// at the cell's anchor point, turned by the cell's orientation. The
    /// asset has exactly one root. The instance goes when the cell's tile
    /// changes. An asset that is not a node asset is refused when the
    /// tilemap spawns it, with one error, and its cells hold no instance.
    pub scene: Option<AssetRef<NodeAsset>>,
    /// Whether the tile draws its parts. A scene tile whose scene brings
    /// its own visuals turns this off; collision and navigation do not
    /// depend on it.
    pub draw: bool,
}

/// The mesh tiles of a [`Tilemap3D`](super::Tilemap3D), sorted by id.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tileset3D {
    tiles: Vec<TileDef3D>,
    auto_tile_sets: Vec<AutoTileSet>,
}

impl Tileset3D {
    /// A tileset of `tiles`, sorted by id, or the first id two tiles share.
    pub(crate) fn new(tiles: Vec<TileDef3D>) -> Result<Self, u32> {
        Self::from_parts(tiles, Vec::new())
    }

    pub(crate) fn from_parts(mut tiles: Vec<TileDef3D>, auto_tile_sets: Vec<AutoTileSet>) -> Result<Self, u32> {
        tiles.sort_by_key(|tile| tile.id);
        if let Some(pair) = tiles.windows(2).find(|pair| pair[0].id == pair[1].id) {
            return Err(pair[0].id);
        }
        Ok(Self { tiles, auto_tile_sets })
    }

    /// Every tile, sorted by id.
    pub(crate) fn all_tiles(&self) -> &[TileDef3D] {
        &self.tiles
    }

    pub(crate) fn tile_by_id(&self, id: u32) -> Option<&TileDef3D> {
        self.tiles
            .binary_search_by_key(&id, |tile| tile.id)
            .ok()
            .map(|index| &self.tiles[index])
    }

    pub(crate) fn auto_tile_sets(&self) -> &[AutoTileSet] {
        &self.auto_tile_sets
    }
}

impl Resource for Tileset3D {}
impl Asset for Tileset3D {
    const TYPE_NAME: &'static str = "acacia.tilemap.tileset3d";
}

/// The loaded tileset of `handle`, from the handle itself or the asset
/// server's copy of it.
pub fn loaded_tileset(
    server: Option<&acacia_loader::AssetServer>,
    handle: &acacia_loader::Handle<Tileset3D>,
) -> Option<std::sync::Arc<Tileset3D>> {
    if let Some(tileset) = handle.get() {
        return Some(tileset);
    }
    if handle.id() == AssetId::NIL {
        return None;
    }
    server?.get_handle::<Tileset3D>(handle.id())?.get()
}

/// How the source names a tile's collision.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "snake_case")]
pub enum StoredTileCollisionKind3D {
    None,
    #[default]
    Box,
    Mesh,
}

/// The baked form of a [`TileBox3D`].
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct StoredTileBox3D {
    pub center: [f32; 3],
    pub size: [f32; 3],
}

/// The baked form of a [`TilePart3D`].
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct StoredTilePart3D {
    pub mesh: AssetId,
    pub material: AssetId,
    #[serde(default)]
    pub translation: [f32; 3],
    #[serde(default = "identity_rotation")]
    pub rotation: [f32; 4],
    #[serde(default = "unit_scale")]
    pub scale: [f32; 3],
}

/// The baked form of a [`TileDef3D`].
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct StoredTileDef3D {
    pub id: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub preview: Option<AssetId>,
    #[serde(default)]
    pub collision: StoredTileCollisionKind3D,
    #[serde(default, rename = "box")]
    pub collision_box: Option<StoredTileBox3D>,
    #[serde(default)]
    pub collision_mesh: Option<AssetId>,
    #[serde(default)]
    pub navigation: TileNavigationSource3D,
    #[serde(default)]
    pub navigation_area: Option<u8>,
    #[serde(default)]
    pub shadow_casting_mode: ShadowCastingMode,
    #[serde(default)]
    pub parts: Vec<StoredTilePart3D>,
    #[serde(default)]
    pub properties: HashMap<String, acacia_binary::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_tile: Option<StoredAutoTile>,
    /// See [`TileDef3D::scene`]. Omitted when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<AssetId>,
    /// See [`TileDef3D::draw`]. Omitted when true.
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

/// The baked form of a [`Tileset3D`]: the source table with every asset
/// reference baked to its id.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct StoredTileset3D {
    /// The `type` header of the source.
    #[serde(rename = "type", default)]
    pub type_name: Option<String>,
    #[serde(default)]
    pub tiles: Vec<StoredTileDef3D>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_tile_sets: Vec<StoredAutoTileSet>,
}

#[cfg(feature = "authoring")]
impl StoredTileset3D {
    /// Validate through the runtime loader and encode a typed Tileset3D source.
    pub fn to_source(&self) -> Result<String, super::tileset_loader::Tileset3DError> {
        super::tileset_loader::tileset_from_stored(self.clone())?;
        let mut stored = self.clone();
        stored.type_name = Some(Tileset3D::TYPE_NAME.into());
        toml::to_string_pretty(&stored).map_err(super::tileset_loader::Tileset3DError::EncodeToml)
    }
}

fn identity_rotation() -> [f32; 4] {
    [0.0, 0.0, 0.0, 1.0]
}

fn unit_scale() -> [f32; 3] {
    [1.0; 3]
}

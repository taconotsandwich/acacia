//! Tileset asset types.
//!
//! A [`Tileset`] is a runtime asset that references a packed `TextureAtlas`
//! and carries per-tile definitions: a UV rect within the atlas, an optional
//! collision shape, and a free-form properties table. The on-disk counterpart
//! [`StoredTileset`] is what [`crate::loader::TilesetLoader`] deserialises
//! from a `.tileset` TOML cache file.
//!
//! These types follow the same pattern as `Sprite` / `TextureAtlas` in
//! `acacia-render2d`: the runtime form holds a typed [`Handle`] and `glam`
//! vector types, while the stored form holds raw `AssetId` and `[f32; 2]`
//! arrays so the on-disk representation is portable and TOML-friendly.

use std::collections::HashMap;

use acacia_core::{Asset, AssetId, Resource};
use acacia_loader::Handle;
use acacia_render2d::{Rect2, TextureAtlas};
use glam::{UVec2, Vec2};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Runtime types (no serde — these hold Handle<T>)
// ---------------------------------------------------------------------------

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

/// Per-tile definition within a [`Tileset`].
#[derive(Debug, Clone)]
pub struct TileDef {
    /// UV rect within the atlas, in pixel coordinates.
    pub sprite_rect: Rect2,
    /// Anchor point in pixels from the sprite rect's top-left corner
    /// (image space: +X right, +Y down). The renderer places this pixel on
    /// the cell's centre point, letting a tile's drawn quad be larger than
    /// the grid cell (tall iso walls, trees). `None` anchors at the sprite
    /// rect's centre, which reproduces uniform cell-sized rendering when
    /// the rect matches `tile_size`.
    pub anchor: Option<Vec2>,
    /// Optional collision shape. Tiles with `None` have no collision.
    pub collision: Option<TileCollision>,
    /// Free-form per-tile properties from the importer (e.g.
    /// `"walkable": true`, `"damage": 5`).
    pub properties: HashMap<String, acacia_binary::Value>,
}

impl TileDef {
    /// Minimal tile definition: just a UV rect, no collision, no properties.
    /// Intended for tests and code that builds tilesets directly.
    pub fn from_rect(sprite_rect: Rect2) -> Self {
        Self {
            sprite_rect,
            anchor: None,
            collision: None,
            properties: HashMap::new(),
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
    pub fn tile(&self, id: u16) -> Option<&TileDef> {
        self.tiles.get(id as usize)
    }
}

impl Resource for Tileset {}
impl Asset for Tileset {}

// ---------------------------------------------------------------------------
// Stored types — serde-friendly, hold AssetId references
// ---------------------------------------------------------------------------

/// On-disk representation of [`TileCollision`].
///
/// TOML form:
/// ```toml
/// collision = { kind = "full" }
/// # or
/// collision = { kind = "shape", points = [[0.0, 0.0], [16.0, 0.0], [16.0, 16.0]] }
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StoredTileCollision {
    Full,
    Shape { points: Vec<[f32; 2]> },
}

/// On-disk representation of a [`TileDef`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredTileDef {
    pub sprite_rect: Rect2,
    /// Anchor pixel from the sprite rect's top-left (+Y down); see
    /// [`TileDef::anchor`]. Omitted = centred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<[f32; 2]>,
    #[serde(default)]
    pub collision: Option<StoredTileCollision>,
    #[serde(default)]
    pub properties: HashMap<String, acacia_binary::Value>,
}

/// On-disk representation of a [`Tileset`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredTileset {
    pub atlas: AssetId,
    pub tile_size: [u32; 2],
    #[serde(default)]
    pub tiles: Vec<StoredTileDef>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_collision_full_toml_round_trip() {
        let c = StoredTileCollision::Full;
        let toml_text = toml::to_string(&c).expect("serialize");
        let parsed: StoredTileCollision = toml::from_str(&toml_text).expect("deserialize");
        assert_eq!(parsed, c);
    }

    #[test]
    fn tile_collision_shape_toml_round_trip() {
        let c = StoredTileCollision::Shape {
            points: vec![[0.0, 0.0], [16.0, 0.0], [16.0, 16.0], [0.0, 16.0]],
        };
        let toml_text = toml::to_string(&c).expect("serialize");
        let parsed: StoredTileCollision = toml::from_str(&toml_text).expect("deserialize");
        assert_eq!(parsed, c);
    }

    #[test]
    fn tile_def_defaults_collision_and_properties_when_absent() {
        let stored: StoredTileDef = toml::from_str(
            r#"
sprite_rect = { min = [0.0, 0.0], max = [16.0, 16.0] }
"#,
        )
        .expect("deserialize");
        assert!(stored.collision.is_none());
        assert!(stored.properties.is_empty());
        assert_eq!(stored.sprite_rect.min, Vec2::ZERO);
        assert_eq!(stored.sprite_rect.max, Vec2::new(16.0, 16.0));
    }

    #[test]
    fn stored_tileset_toml_round_trip_with_mixed_collision_kinds() {
        let stored = StoredTileset {
            atlas: AssetId::new(),
            tile_size: [16, 16],
            tiles: vec![
                StoredTileDef {
                    sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
                    anchor: None,
                    collision: Some(StoredTileCollision::Full),
                    properties: HashMap::new(),
                },
                StoredTileDef {
                    sprite_rect: Rect2::new(Vec2::new(16.0, 0.0), Vec2::new(32.0, 16.0)),
                    anchor: Some([96.0, 235.0]),
                    collision: Some(StoredTileCollision::Shape {
                        points: vec![[0.0, 0.0], [16.0, 0.0], [8.0, 16.0]],
                    }),
                    properties: {
                        let mut m = HashMap::new();
                        m.insert("walkable".into(), acacia_binary::Value::Boolean(false));
                        m.insert("damage".into(), acacia_binary::Value::Integer(5));
                        m
                    },
                },
                StoredTileDef {
                    sprite_rect: Rect2::new(Vec2::new(32.0, 0.0), Vec2::new(48.0, 16.0)),
                    anchor: None,
                    collision: None,
                    properties: HashMap::new(),
                },
            ],
        };
        let text = toml::to_string(&stored).expect("serialize");
        let parsed: StoredTileset = toml::from_str(&text).expect("deserialize");
        assert_eq!(parsed.atlas, stored.atlas);
        assert_eq!(parsed.tile_size, [16, 16]);
        assert_eq!(parsed.tiles.len(), 3);
        assert!(matches!(
            parsed.tiles[0].collision,
            Some(StoredTileCollision::Full)
        ));
        match &parsed.tiles[1].collision {
            Some(StoredTileCollision::Shape { points }) => {
                assert_eq!(points.len(), 3);
                assert_eq!(points[2], [8.0, 16.0]);
            }
            other => panic!("expected Shape, got {other:?}"),
        }
        assert!(parsed.tiles[2].collision.is_none());
        assert_eq!(
            parsed.tiles[1].properties.get("damage"),
            Some(&acacia_binary::Value::Integer(5))
        );
        assert_eq!(parsed.tiles[0].anchor, None);
        assert_eq!(parsed.tiles[1].anchor, Some([96.0, 235.0]));
        assert!(
            !toml::to_string(&parsed.tiles[0])
                .unwrap()
                .contains("anchor"),
            "centred tiles must omit the anchor key"
        );
    }

    #[test]
    fn tileset_tile_lookup_returns_definition_or_none() {
        let ts = Tileset {
            atlas: Handle::<TextureAtlas>::new(AssetId::new()),
            tile_size: UVec2::new(16, 16),
            tiles: vec![
                TileDef::from_rect(Rect2::new(Vec2::ZERO, Vec2::splat(16.0))),
                TileDef::from_rect(Rect2::new(Vec2::new(16.0, 0.0), Vec2::new(32.0, 16.0))),
            ],
        };
        assert!(ts.tile(0).is_some());
        assert_eq!(ts.tile(1).unwrap().sprite_rect.min, Vec2::new(16.0, 0.0));
        assert!(ts.tile(2).is_none());
    }
}

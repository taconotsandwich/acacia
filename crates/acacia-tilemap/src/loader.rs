//! Loader bridging the on-disk [`StoredTileset`] cache file and the
//! runtime [`Tileset`] handle graph.
//!
//! Pattern mirrors `acacia-material` (the original reference) via
//! `acacia-render2d::loader`: deserialise the stored form, resolve every
//! `AssetId` field through `LoadContext::add_dependency`, then wrap the
//! resolved id in a typed [`Handle`].

use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::Handle;
use acacia_render2d::TextureAtlas;
use glam::{UVec2, Vec2};

use crate::tileset::{StoredTileCollision, StoredTileset, TileCollision, TileDef, Tileset};

/// Loads `.tileset` cache files into [`Tileset`].
pub struct TilesetLoader;

impl AssetLoader for TilesetLoader {
    type Asset = Tileset;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Tileset, AssetError> {
        let stored: StoredTileset = decode_stored_tileset(bytes)?;

        ctx.add_dependency(stored.atlas);
        let atlas = Handle::<TextureAtlas>::new(stored.atlas);

        let tiles = stored
            .tiles
            .into_iter()
            .map(|t| TileDef {
                sprite_rect: t.sprite_rect,
                anchor: t.anchor.map(|a| Vec2::new(a[0], a[1])),
                collision: t.collision.map(stored_to_runtime_collision),
                properties: t.properties,
            })
            .collect();

        Ok(Tileset {
            atlas,
            tile_size: UVec2::new(stored.tile_size[0], stored.tile_size[1]),
            tiles,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["tileset"]
    }
}

/// Decode a `.tileset` cache payload that may be either a binary `AVAL` value
/// (emitted by the importer) or TOML text (legacy dev caches and loader tests).
/// The leading four bytes disambiguate the two encodings.
fn decode_stored_tileset(bytes: &[u8]) -> Result<StoredTileset, AssetError> {
    if bytes.starts_with(b"AVAL") {
        let value = acacia_loader::binary_value::decode(bytes)
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        value
            .try_into()
            .map_err(|e: toml::de::Error| AssetError::Deserialize(e.to_string()))
    } else {
        let text =
            std::str::from_utf8(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;
        toml::from_str(text).map_err(|e| AssetError::Deserialize(e.to_string()))
    }
}

fn stored_to_runtime_collision(stored: StoredTileCollision) -> TileCollision {
    match stored {
        StoredTileCollision::Full => TileCollision::Full,
        StoredTileCollision::Shape { points } => {
            TileCollision::Shape(points.into_iter().map(|p| Vec2::new(p[0], p[1])).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_render2d::Rect2;
    use std::collections::HashMap;

    use crate::tileset::StoredTileDef;

    fn serialise(stored: &StoredTileset) -> Vec<u8> {
        toml::to_string(stored).expect("serialize").into_bytes()
    }

    #[test]
    fn loader_resolves_atlas_handle_and_records_dependency() {
        let atlas_id = AssetId::new();
        let stored = StoredTileset {
            atlas: atlas_id,
            tile_size: [16, 16],
            tiles: vec![StoredTileDef {
                sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
                anchor: None,
                collision: None,
                properties: HashMap::new(),
            }],
        };
        let bytes = serialise(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let ts = TilesetLoader.load(&bytes, &mut ctx).expect("load tileset");
        assert_eq!(ts.atlas.id(), atlas_id);
        assert_eq!(ctx.dependencies, vec![atlas_id]);
        assert_eq!(ts.tile_size, UVec2::new(16, 16));
        assert_eq!(ts.tiles.len(), 1);
        assert!(ts.tiles[0].collision.is_none());
    }

    #[test]
    fn loader_translates_stored_collisions_to_runtime_variants() {
        let stored = StoredTileset {
            atlas: AssetId::new(),
            tile_size: [8, 8],
            tiles: vec![
                StoredTileDef {
                    sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(8.0)),
                    anchor: None,
                    collision: Some(StoredTileCollision::Full),
                    properties: HashMap::new(),
                },
                StoredTileDef {
                    sprite_rect: Rect2::new(Vec2::new(8.0, 0.0), Vec2::new(16.0, 8.0)),
                    anchor: None,
                    collision: Some(StoredTileCollision::Shape {
                        points: vec![[0.0, 0.0], [8.0, 0.0], [4.0, 8.0]],
                    }),
                    properties: HashMap::new(),
                },
            ],
        };
        let bytes = serialise(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let ts = TilesetLoader.load(&bytes, &mut ctx).expect("load tileset");
        assert!(matches!(ts.tiles[0].collision, Some(TileCollision::Full)));
        match &ts.tiles[1].collision {
            Some(TileCollision::Shape(points)) => {
                assert_eq!(points.len(), 3);
                assert_eq!(points[2], Vec2::new(4.0, 8.0));
            }
            other => panic!("expected Shape, got {other:?}"),
        }
    }

    #[test]
    fn loader_carries_per_tile_properties_into_runtime() {
        let stored = StoredTileset {
            atlas: AssetId::new(),
            tile_size: [16, 16],
            tiles: vec![StoredTileDef {
                sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
                anchor: None,
                collision: None,
                properties: {
                    let mut m = HashMap::new();
                    m.insert("walkable".into(), toml::Value::Boolean(true));
                    m
                },
            }],
        };
        let bytes = serialise(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let ts = TilesetLoader.load(&bytes, &mut ctx).expect("load tileset");
        assert_eq!(
            ts.tiles[0].properties.get("walkable"),
            Some(&toml::Value::Boolean(true))
        );
    }

    #[test]
    fn loader_rejects_non_utf8_bytes() {
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TilesetLoader
            .load(&[0xff, 0xfe, 0xfd], &mut ctx)
            .expect_err("non-utf8 should fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_rejects_malformed_toml() {
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TilesetLoader
            .load(b"this is not = valid = toml", &mut ctx)
            .expect_err("malformed toml should fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }

    #[test]
    fn loader_advertises_tileset_extension() {
        assert_eq!(TilesetLoader.extensions(), &["tileset"]);
    }

    #[test]
    fn loader_rejects_valid_toml_missing_required_fields() {
        // TOML parses fine but is missing `atlas` and `tile_size`. Should
        // surface as `AssetError::Deserialize`, not a panic.
        let mut ctx = LoadContext::new(AssetId::new());
        let err = TilesetLoader
            .load(b"tiles = []\n", &mut ctx)
            .expect_err("missing required fields must fail");
        assert!(matches!(err, AssetError::Deserialize(_)));
    }
}

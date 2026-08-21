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

/// Loads baked binary `.acaciadata` records into [`Tileset`].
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
        &["acaciadata"]
    }
}

/// Decode an importer-emitted binary `AVAL` tileset cache payload.
fn decode_stored_tileset(bytes: &[u8]) -> Result<StoredTileset, AssetError> {
    let value = acacia_binary::binary_value::decode(bytes)
        .map_err(|error| AssetError::Deserialize(error.to_string()))?;
    acacia_binary::from_value(value).map_err(|error| AssetError::Deserialize(error.to_string()))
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
#[path = "tests/loader/mod.rs"]
mod tests;

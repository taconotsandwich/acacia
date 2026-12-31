//! Loader bridging the on-disk [`StoredTileset2D`] cache file and the
//! runtime [`Tileset2D`] handle graph.
//!
//! Pattern mirrors `acacia-material` (the original reference) via
//! `acacia-render2d::loader`: deserialise the stored form, resolve every
//! `AssetId` field through `LoadContext::add_dependency`, then wrap the
//! resolved id in a typed [`Handle`].

use acacia_core::{AssetId, AssetRef};
#[cfg(feature = "render")]
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_render2d::TextureAtlas;
use acacia_tilemap_core::engine::validate_stored_auto_tiles;
use glam::{UVec2, Vec2};

use crate::tileset::{
    StoredTileCollision2D, StoredTileNavigation2D, StoredTileOccluder2D, StoredTileset2D, TileAnimationFrame,
    TileCollision2D, TileDef2D, TileNavigation2D, TileNavigationShape2D, TileOccluder2D, Tileset2D,
};

/// Loads baked binary `.acaciadata` records into [`Tileset2D`].
pub struct Tileset2DLoader;

impl AssetLoader for Tileset2DLoader {
    type Asset = Tileset2D;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Tileset2D, AssetError> {
        let stored: StoredTileset2D = decode_stored_tileset(bytes)?;

        ctx.add_dependency(stored.atlas);
        let atlas = Handle::<TextureAtlas>::new(stored.atlas);

        let normal_atlas_id = stored.normal_atlas.filter(|&id| id != AssetId::NIL);
        if let Some(id) = normal_atlas_id {
            ctx.add_dependency(id);
        }
        #[cfg(feature = "render")]
        let normal_atlas = normal_atlas_id.map(Handle::<Texture>::new);

        let (auto_tile_sets, auto_tiles) = validate_stored_auto_tiles(
            &stored.auto_tile_sets,
            stored
                .tiles
                .iter()
                .enumerate()
                .map(|(tile_id, tile)| (tile_id as u32, tile.auto_tile.as_ref())),
            false,
        )
        .map_err(|error| AssetError::Deserialize(error.to_string()))?;

        let tile_count = stored.tiles.len();
        let tiles = stored
            .tiles
            .into_iter()
            .zip(auto_tiles)
            .enumerate()
            .map(|(tile_id, (t, auto_tile))| -> Result<TileDef2D, AssetError> {
                validate_animation(tile_id, &t.animation, tile_count)?;
                let occluder = t
                    .occluder
                    .map(|occluder| stored_to_runtime_occluder(tile_id, occluder))
                    .transpose()?;
                let scene = t.scene.filter(|&id| id != AssetId::NIL);
                if let Some(id) = scene {
                    ctx.add_dependency(id);
                }
                let scene = scene.map(AssetRef::new);
                Ok(TileDef2D {
                    sprite_rect: t.sprite_rect,
                    anchor: t.anchor.map(|a| Vec2::new(a[0], a[1])),
                    collision: t.collision.map(stored_to_runtime_collision),
                    navigation: t.navigation.map(stored_to_runtime_navigation),
                    occluder,
                    properties: t.properties,
                    animation: t.animation,
                    auto_tile,
                    scene,
                    draw: t.draw,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Tileset2D {
            atlas,
            normal_atlas_id,
            #[cfg(feature = "render")]
            normal_atlas,
            tile_size: UVec2::new(stored.tile_size[0], stored.tile_size[1]),
            tiles,
            auto_tile_sets,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

/// Decode an importer-emitted binary `AVAL` tileset cache payload.
fn decode_stored_tileset(bytes: &[u8]) -> Result<StoredTileset2D, AssetError> {
    let value =
        acacia_binary::binary_value::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
    acacia_binary::from_value(value).map_err(|error| AssetError::Deserialize(error.to_string()))
}

/// Reject animation frames the renderer cannot play: every frame must draw a
/// tile of this tileset and show for a finite, positive duration.
fn validate_animation(tile_id: usize, frames: &[TileAnimationFrame], tile_count: usize) -> Result<(), AssetError> {
    for (index, frame) in frames.iter().enumerate() {
        if frame.tile_id as usize >= tile_count {
            return Err(AssetError::Deserialize(format!(
                "tile {tile_id} animation frame {index} draws tile {}, but the tileset has {tile_count} tiles",
                frame.tile_id
            )));
        }
        if !frame.duration_secs.is_finite() || frame.duration_secs <= 0.0 {
            return Err(AssetError::Deserialize(format!(
                "tile {tile_id} animation frame {index} duration must be finite and greater than zero, got {}",
                frame.duration_secs
            )));
        }
    }
    Ok(())
}

fn stored_to_runtime_collision(stored: StoredTileCollision2D) -> TileCollision2D {
    match stored {
        StoredTileCollision2D::Full => TileCollision2D::Full,
        StoredTileCollision2D::Shape { points } => {
            TileCollision2D::Shape(points.into_iter().map(|p| Vec2::new(p[0], p[1])).collect())
        }
    }
}

fn stored_to_runtime_navigation(stored: StoredTileNavigation2D) -> TileNavigation2D {
    match stored {
        StoredTileNavigation2D::Full { area } => TileNavigation2D {
            area,
            shape: TileNavigationShape2D::Full,
        },
        StoredTileNavigation2D::Polygons { polygons, area } => TileNavigation2D {
            area,
            shape: TileNavigationShape2D::Polygons(
                polygons
                    .into_iter()
                    .map(|points| points.into_iter().map(Vec2::from).collect())
                    .collect(),
            ),
        },
    }
}

fn stored_to_runtime_occluder(tile_id: usize, stored: StoredTileOccluder2D) -> Result<TileOccluder2D, AssetError> {
    match stored {
        StoredTileOccluder2D::SameAsCollision {} => Ok(TileOccluder2D::SameAsCollision),
        StoredTileOccluder2D::Polygons { polygons } => {
            if polygons.is_empty() {
                return Err(AssetError::Deserialize(format!(
                    "tile {tile_id} occluder polygons must not be empty"
                )));
            }
            let mut runtime = Vec::with_capacity(polygons.len());
            for (poly_index, points) in polygons.into_iter().enumerate() {
                if points.len() < 3 {
                    return Err(AssetError::Deserialize(format!(
                        "tile {tile_id} occluder polygon {poly_index} must have at least 3 vertices, got {}",
                        points.len()
                    )));
                }
                let mut converted = Vec::with_capacity(points.len());
                for (vertex_index, [x, y]) in points.into_iter().enumerate() {
                    if !x.is_finite() || !y.is_finite() {
                        return Err(AssetError::Deserialize(format!(
                            "tile {tile_id} occluder polygon {poly_index} vertex {vertex_index} \
                             must be finite, got [{x}, {y}]"
                        )));
                    }
                    converted.push(Vec2::new(x, y));
                }
                runtime.push(converted);
            }
            Ok(TileOccluder2D::Polygons(runtime))
        }
    }
}

#[cfg(test)]
#[path = "tests/loader/mod.rs"]
mod tests;

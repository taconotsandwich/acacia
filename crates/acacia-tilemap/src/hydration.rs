//! Tile-data hydration system.
//!
//! A `Tilemap2D` deserialised from a node file starts with empty
//! [`cell_bounds`](crate::Tilemap2D::cell_bounds); the real bounds and
//! cells live in the separate [`TileData2D`] binary asset referenced by
//! [`tile_data`](crate::Tilemap2D::tile_data). This module's system polls
//! every frame, checks whether the asset is loaded, and applies the decoded
//! bounds and cells to the component once it's ready.
//!
//! The system is idempotent: once a tilemap has applied the `TileData2D` it
//! references, the system is a no-op for it until the handle changes.

use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::AssetId;
use acacia_ecs::Component;
use acacia_ecs::world::World;
use acacia_loader::Handle;

use crate::tile_data::TileData2D;
use crate::tilemap::Tilemap2D;
use acacia_tilemap_core::engine::{HydratableTilemap, hydrate_tilemaps};

/// The tile-data asset last applied to a tilemap. Hydration skips the
/// tilemap while it still references that asset, so later runtime edits
/// stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
pub struct TilemapHydrationState {
    pub tile_data: AssetId,
}

impl HydratableTilemap for Tilemap2D {
    type Marker = TilemapHydrationState;
    type Data = TileData2D;

    fn tile_data_handle(&self) -> &Handle<Self::Data> {
        Tilemap2DHandles::tile_data_handle(self)
    }

    fn marker_tile_data(marker: &Self::Marker) -> AssetId {
        marker.tile_data
    }

    fn make_marker(tile_data: AssetId) -> Self::Marker {
        TilemapHydrationState { tile_data }
    }

    fn matches_tile_data(&self, data: &Self::Data) -> bool {
        self.cell_bounds() == data.cell_bounds() && self.tiles() == data.tiles()
    }

    fn apply_tile_data(&mut self, data: &Self::Data) {
        self.replace_tile_data(data);
    }
}

/// `PreRender` system: for every entity with a [`Tilemap2D`] that references
/// a [`TileData2D`] asset it has not applied yet, copy the asset's bounds and
/// cells into the component. Skips entities with no tile-data asset or whose
/// asset is missing or still loading.
pub fn hydrate_tilemap_2d_tiles_system(world: &mut World) {
    hydrate_tilemaps::<Tilemap2D>(world);
}

#[cfg(test)]
#[path = "tests/hydration/mod.rs"]
mod tests;

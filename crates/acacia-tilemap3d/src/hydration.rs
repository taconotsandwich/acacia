//! Copy each `Tilemap3D`'s [`TileData3D`] asset into the component once it
//! loads.
//!
//! A `Tilemap3D` read from a node file starts with no cells; they live in
//! the asset its [`tile_data`](Tilemap3D::tile_data) handle names. Once a
//! tilemap applied that asset, hydration leaves it alone until the handle
//! names another, so runtime edits stay.

use crate::engine::Tilemap3DHandles;
use acacia_core::AssetId;
use acacia_ecs::Component;
use acacia_ecs::world::World;
use acacia_loader::Handle;

use acacia_tilemap_core::engine::{HydratableTilemap, hydrate_tilemaps};

use super::cells::TileData3D;
use super::tilemap::Tilemap3D;

/// The tile-data asset last applied to a tilemap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
pub struct Tilemap3DHydrationState {
    pub tile_data: AssetId,
}

impl HydratableTilemap for Tilemap3D {
    type Marker = Tilemap3DHydrationState;
    type Data = TileData3D;

    fn tile_data_handle(&self) -> &Handle<Self::Data> {
        Tilemap3DHandles::tile_data_handle(self)
    }

    fn marker_tile_data(marker: &Self::Marker) -> AssetId {
        marker.tile_data
    }

    fn make_marker(tile_data: AssetId) -> Self::Marker {
        Tilemap3DHydrationState { tile_data }
    }

    fn matches_tile_data(&self, data: &Self::Data) -> bool {
        self.cells() == data
    }

    fn apply_tile_data(&mut self, data: &Self::Data) {
        self.replace_tile_data(data);
    }
}

/// `PreRender` system: apply the loaded [`TileData3D`] of every
/// [`Tilemap3D`] that has not applied it yet. Tilemaps with no tile data, or
/// whose asset is missing or still loading, are skipped.
pub fn hydrate_tilemap_3d_cells_system(world: &mut World) {
    hydrate_tilemaps::<Tilemap3D>(world);
}

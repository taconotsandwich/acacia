//! `Tilemap3D`: a sparse, chunked 3D grid of mesh tiles.
//!
//! - [`CellOrientation`] and [`CellAxis`]: the 24 axis-aligned rotations a
//!   cell can take
//! - [`TileCell3D`], [`Chunk3D`] and [`TileData3D`]: cells kept in
//!   16x16x16 chunks, only where a cell was set, with bounds that grow
//! - [`Tilemap3D`]: the component, with cell, local and world coordinates
//!   on a square or hexagonal [`TilemapCellLayout`]
//! - [`CellHit`]: the first occupied cell along a ray, from
//!   [`Tilemap3D::raycast`] or [`TileData3D::raycast`]
//! - [`Tileset3D`] and the [`TileData3D`] asset, their loaders, the node
//!   descriptor and the hydration that copies the cells in
//! - [`TilemapRenderPlugin3D`] (feature `render-3d`): every chunk drawn
//!   as static instance batches, one per tile part
//! - scene tiles: one node instance per cell whose tile names a node asset,
//!   kept by [`sync_tilemap_3d_scene_tiles_system`]
//! - chunk colliders (feature `physics-3d`): one trimesh child per chunk
//!   of a tilemap whose entity carries a `Rigidbody3D`
//! - navigation sources (feature `navigation-3d`): maintains a
//!   `NavMeshSource3D` of chunk triangles per navigation area on each active
//!   tilemap

#![forbid(unsafe_code)]

mod auto_tile;
mod cells;
#[cfg(any(feature = "physics-3d", feature = "navigation-3d"))]
mod collision;
mod coordinates;
mod hydration;
#[cfg(any(feature = "render-3d", feature = "physics-3d", feature = "navigation-3d"))]
mod meshes;
#[cfg(feature = "navigation-3d")]
mod navigation;
mod orientation;
mod plugin;
mod raycast;
#[cfg(feature = "render-3d")]
mod render;
#[cfg(feature = "render-3d")]
mod render_plugin;
mod scene_tiles;
mod serde;
mod tile_data;
mod tilemap;
mod tileset;
mod tileset_loader;

pub use self::serde::register_tilemap_3d_descriptor;
pub use cells::{
    CHUNK_SIZE, Chunk3D, TileCell3D, TileData3D, TilemapBoundsError3D, chunk_cell, chunk_key, local_index,
};
#[cfg(feature = "physics-3d")]
pub use collision::{
    ChunkColliderChild, ChunkColliderState, GENERATE_TILEMAP3D_COLLIDERS_SET, generate_tilemap_3d_colliders_system,
};
pub use coordinates::TilePlacement;
pub use hydration::{Tilemap3DHydrationState, hydrate_tilemap_3d_cells_system};
#[cfg(feature = "navigation-3d")]
pub use navigation::{GENERATE_TILEMAP3D_NAVIGATION_SET, tilemap_3d_navigation_sources_system};
pub use orientation::{CellAxis, CellOrientation};
pub use plugin::{HYDRATE_TILEMAP3D_SET, SYNC_TILEMAP3D_SCENE_TILES_SET, TilemapPlugin3D};
pub use raycast::CellHit;
#[cfg(feature = "render-3d")]
pub use render::{Tilemap3DRenderCache, build_tilemap_3d_batches_system};
#[cfg(feature = "render-3d")]
pub use render_plugin::{BUILD_TILEMAP3D_BATCHES_SET, TilemapRenderPlugin3D};
pub use scene_tiles::{TilemapSceneTileChild3D, TilemapSceneTileState3D, sync_tilemap_3d_scene_tiles_system};
pub use tile_data::{TileData3DDecodeError, TileData3DLoader};
pub use tilemap::{Tilemap3D, Tilemap3DSettingError, TilemapCellLayout};
pub use tileset::{
    StoredTileBox3D, StoredTileCollisionKind3D, StoredTileDef3D, StoredTilePart3D, StoredTileset3D, TileBox3D,
    TileCollision3D, TileDef3D, TileNavigationSource3D, TilePart3D, Tileset3D, loaded_tileset,
};
pub use tileset_loader::{Tileset3DError, Tileset3DLoader};

pub mod engine;
pub mod script;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(test)]
#[path = "tests/tilemap3d/mod.rs"]
mod tests;

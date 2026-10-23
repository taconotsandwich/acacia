//! `Tilemap3D`: a sparse, chunked 3D grid of mesh tiles.
//!
//! - [`CellOrientation`] and [`CellAxis`]: the 24 axis-aligned rotations a
//!   cell can take
//! - [`TileCell3D`], [`Chunk3D`] and [`TileData3D`]: cells kept in
//!   16x16x16 chunks, only where a cell was set, with bounds that grow
//! - [`Tilemap3D`]: the component, with cell, local and world coordinates
//! - [`CellHit`]: the first occupied cell along a ray, from
//!   [`Tilemap3D::raycast`] or [`TileData3D::raycast`]
//! - [`Tileset3D`] and the [`TileData3D`] asset, their loaders, the node
//!   descriptor and the hydration that copies the cells in
//! - [`TilemapRenderPlugin3D`] (feature `render-3d`): every chunk drawn
//!   as static instance batches, one per tile part
//! - chunk colliders (feature `physics-3d`): one trimesh child per chunk
//!   of a tilemap whose entity carries a `Rigidbody3D`
//! - [`add_tilemap3d_navigation_surfaces`] (feature `navigation-3d`): the
//!   chunk triangles as navmesh bake surfaces
//! - [`ffi`] (feature `ffi`): the C ABI scripts edit and query a
//!   tilemap through, and the managed `TileData3D` codec

mod cells;
#[cfg(any(feature = "physics-3d", feature = "navigation-3d"))]
mod collision;
mod coordinates;
#[cfg(feature = "ffi")]
pub mod ffi;
mod hydration;
#[cfg(any(
    feature = "render-3d",
    feature = "physics-3d",
    feature = "navigation-3d"
))]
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
mod serde;
mod tile_data;
mod tilemap;
mod tileset;
mod tileset_loader;

pub use self::serde::register_tilemap3d_descriptor;
pub use cells::{
    chunk_cell, chunk_key, local_index, Chunk3D, TileCell3D, TileData3D, TilemapBoundsError3D,
    CHUNK_SIZE,
};
#[cfg(feature = "physics-3d")]
pub use collision::{
    generate_tilemap3d_colliders_system, ChunkColliderChild, ChunkColliderState,
    GENERATE_TILEMAP3D_COLLIDERS_SET,
};
pub use hydration::{hydrate_tilemap3d_cells_system, Tilemap3DHydrationState};
#[cfg(feature = "navigation-3d")]
pub use navigation::add_tilemap3d_navigation_surfaces;
pub use orientation::{CellAxis, CellOrientation};
pub use plugin::{TilemapPlugin3D, HYDRATE_TILEMAP3D_SET};
pub use raycast::CellHit;
#[cfg(feature = "render-3d")]
pub use render::{build_tilemap3d_batches_system, Tilemap3DRenderCache};
#[cfg(feature = "render-3d")]
pub use render_plugin::{TilemapRenderPlugin3D, BUILD_TILEMAP3D_BATCHES_SET};
pub use tile_data::{TileData3DDecodeError, TileData3DLoader};
pub use tilemap::{Tilemap3D, Tilemap3DSettingError};
pub use tileset::{
    StoredTileBox3D, StoredTileCollisionKind3D, StoredTileDef3D, StoredTilePart3D, StoredTileset3D,
    TileBox3D, TileCollision3D, TileDef3D, TileNavigationSource, TilePart3D, Tileset3D,
};
pub use tileset_loader::Tileset3DLoader;

#[cfg(test)]
#[path = "../tests/tilemap3d/mod.rs"]
mod tests;

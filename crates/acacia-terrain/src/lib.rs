//! Terrain authoring runtime for Acacia.
//!
//! This crate implements heightmap-based terrain per spec the design notes.
//! The system is built in slices. Landed so far:
//!
//! - [`HoleMask`]: packed bit-array of per-vertex hole flags
//! - [`TerrainLayer`]: material layer description used by the splatmap blend
//! - [`TerrainData`], [`TerrainTileData`], [`HeightmapFormat`]: pure data
//!   model for terrain assets and per-tile binary payloads
//! - [`Terrain`]: root ECS component referencing a [`TerrainData`] asset
//! - [`StreamingConfig`], [`TileState`]: streaming inputs and the per-tile
//!   lifecycle enum (state machine wiring lands with the streaming slice)
//! - [`TerrainDataLoader`]: TOML loader producing [`TerrainData`] from
//!   `*.terrain` source files (spec sec 9.2)
//! - [`TerrainTileDataLoader`]: binary loader producing [`TerrainTileData`]
//!   from concatenated `THGT`/`TSPL`/`THOL`/`TDTL` chunks (spec sec 9.4)
//! - [`StoredTerrainData`], [`StoredTerrainLayer`]: TOML descriptor types
//!   the loader deserialises before resolving handles
//!
//! Later slices add the ECS streaming systems, GPU upload, clipmap
//! rendering, Rapier collider sync, authoring tools, and the C# wrappers.
//! LZ4 decompression of tile blobs (spec sec 9.4) is deferred to the
//! streaming-system slice that wires the asset I/O end-to-end.

/// Hard upper bound on per-tile vertex resolution.
///
/// The spec table caps practical authoring at 1025 vertices per edge.
/// `8192` leaves four doublings of headroom while bounding the
/// worst-case [`HoleMask`] allocation to a few megabytes. Every
/// resolution-bearing public constructor and decoder rejects values
/// outside `1..=MAX_RESOLUTION` so a malformed or hostile asset
/// cannot drive an `OOM`-class allocation.
pub const MAX_RESOLUTION: u32 = 8192;

pub mod clipmap;
pub mod components;
pub mod data;
pub mod hole_mask;
pub mod layer;
pub mod loader;
pub mod query;
pub mod stored;
pub mod streaming;
pub mod tile_loader;

pub use clipmap::{compute_clipmap_state, snap_to_grid, ClipmapRingInstance, ClipmapState};
pub use components::{StreamingConfig, Terrain, TerrainTile, TileState};
pub use data::{HeightmapFormat, TerrainData, TerrainTileData};
pub use hole_mask::{HoleMask, HoleMaskError, HoleMaskOutOfBounds, RawHoleMask};
pub use layer::TerrainLayer;
pub use loader::TerrainDataLoader;
pub use query::{sample_height_bilinear, sample_height_nearest, sample_normal_central_difference};
pub use stored::{StoredTerrainData, StoredTerrainHeader, StoredTerrainLayer};
pub use streaming::{
    camera_tile_xz_distance, evaluate_tile_transition, spawn_tiles_for_terrain,
    terrain_streaming_system, TileTransition,
};
pub use tile_loader::{TerrainTileDataLoader, TileBlobError};

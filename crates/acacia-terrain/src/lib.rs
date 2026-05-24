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

pub mod components;
pub mod data;
pub mod hole_mask;
pub mod layer;
pub mod loader;
pub mod stored;
pub mod tile_loader;

pub use components::{StreamingConfig, Terrain, TileState};
pub use data::{HeightmapFormat, TerrainData, TerrainTileData};
pub use hole_mask::{HoleMask, HoleMaskOutOfBounds};
pub use layer::TerrainLayer;
pub use loader::TerrainDataLoader;
pub use stored::{StoredTerrainData, StoredTerrainHeader, StoredTerrainLayer};
pub use tile_loader::{TerrainTileDataLoader, TileBlobError};

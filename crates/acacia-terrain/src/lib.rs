//! Terrain authoring runtime for Acacia.
//!
//! This crate implements heightmap-based terrain per spec the design notes.
//! The system is built in slices; only the foundation lands on this branch:
//!
//! - [`HoleMask`]: packed bit-array of per-vertex hole flags
//! - [`TerrainLayer`]: material layer description used by the splatmap blend
//! - [`TerrainData`], [`TerrainTileData`], [`HeightmapFormat`]: pure data
//!   model for terrain assets and per-tile binary payloads
//! - [`Terrain`]: root ECS component referencing a [`TerrainData`] asset
//! - [`StreamingConfig`], [`TileState`]: streaming inputs and the per-tile
//!   lifecycle enum (state machine wiring lands with the streaming slice)
//!
//! Later slices add the TOML/binary loaders, ECS streaming systems, GPU
//! upload, clipmap rendering, Rapier collider sync, authoring tools, and the
//! C# wrappers.

pub mod components;
pub mod data;
pub mod hole_mask;
pub mod layer;

pub use components::{StreamingConfig, Terrain, TileState};
pub use data::{HeightmapFormat, TerrainData, TerrainTileData};
pub use hole_mask::{HoleMask, HoleMaskOutOfBounds};
pub use layer::TerrainLayer;

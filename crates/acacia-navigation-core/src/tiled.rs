//! Tiled navmesh streaming. Splits a single navmesh into a grid of
//! self-contained [`NavMeshTile3D`] blobs keyed by [`TileCoord`], plus a
//! container [`TiledNavMesh3D`] that knits them back together for cross-tile
//! queries.
//!
//! ## Why tiled?
//!
//! The single-mesh [`NavMesh3D`] is fine for sub-kilometer worlds: the bake
//! cost is modest and the runtime BVH amortizes spatial queries cheaply. Once
//! worlds grow into open-world scale (5km+ per side), shipping the entire
//! navmesh in memory becomes wasteful and re-baking the world on a single
//! obstacle change becomes prohibitive. Tiling solves both: each tile is its
//! own ANAV blob streamed in/out on demand, and a tile-local rebake only
//! touches the polygons inside the changed tile (follow-up work).
//!
//! ## Scope of this module
//!
//! This is v1 of tiled streaming. It introduces the data model and the cross-
//! tile query path; it deliberately stops short of:
//!
//! * **Streaming policy.** [`TiledNavMesh3D::load_tile`] is synchronous and
//!   takes a fully-deserialized tile. LRU eviction, distance-based prefetch,
//!   and async loading are downstream concerns.
//! * **Tile-aware baking.** Production tile baking is a follow-up. For
//!   testing and tooling, [`NavMeshTile3D::from_navmesh`] partitions an
//!   already-baked monolithic mesh by tile bounds.
//! * **Agent tile-awareness.** Dimension-owned agent systems consume this
//!   shared tiled query API.
//!
//! Single-mesh behavior is untouched: [`NavMesh3D`] and [`NavMeshQuery3D`]
//! continue to be the primary API. [`TiledNavMesh3D`] is a peer type rather
//! than a replacement.
//!
//! ## Tile addressing
//!
//! Tiles are addressed by integer (x, z) indices in the XZ plane. A world
//! position lies in tile `(floor(x / tile_size), floor(z / tile_size))`. The
//! origin tile `(0, 0)` covers `[0, tile_size)` on each axis; negative
//! coordinates round toward negative infinity so the addressing is dense and
//! continuous.
//!
//! ## Portals
//!
//! Each tile records the polygon edges that cross its boundary as
//! [`TilePortal`] entries. When pathfinding crosses a portal, the
//! destination polygon is resolved by looking up the loaded neighbor tile
//! and finding the polygon whose edge matches the portal's `(edge_a,
//! edge_b)` within tolerance. Unloaded neighbors leave the portal as a dead
//! end (paths cannot cross into unloaded territory).
//!
//! ## ANAV container choice
//!
//! Per-tile ANAV blobs (one blob per tile coord). Each tile is a valid
//! standalone [`NavMesh3D`] under the sole v1 format, so we serialize it
//! verbatim and add a tiny wrapper [`TileEnvelope`] header that records the
//! tile's coord and world bounds. Streaming layers (engines, asset systems)
//! can store tiles in whatever container suits them (directory of files,
//! pak file, etc.) without us prescribing a packaging choice. Multi-tile
//! container files can be assembled trivially as a concatenation of
//! envelopes; we provide [`write_tile`] and [`read_tile`] as the primitives.

mod coord;

pub use coord::TileCoord;

include!("tiled/format.rs");
include!("tiled/mesh.rs");
include!("tiled/query.rs");
include!("tiled/path.rs");
include!("tests/tiled/mod.rs");

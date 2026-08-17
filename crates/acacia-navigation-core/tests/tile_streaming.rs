//! Integration tests for the async tile streaming subsystem
//! ([`acacia_navigation_core::tiled_streaming`] + the streaming surface on
//! [`acacia_navigation_core::TiledNavMesh3D`]).
//!
//! Each test constructs a 3x3 grid of ATIL tile blobs on disk via the
//! tile-aware bake pipeline, configures a [`FilesystemTileSource`] over the
//! tempdir, and drives [`TiledNavMesh3D::tick_streaming`] under a real tokio
//! runtime. The tokio runtime is constructed inside each test (rather than
//! shared) so the test set runs in parallel without contention; the
//! navmesh's LRU ordering is a monotonic `u64` counter that does not depend
//! on the runtime's clock, so no time mocking is required.
//!
//! Tests use small `tokio::time::sleep` calls between `tick_streaming`
//! invocations to give the spawned `tokio::fs::read` tasks time to land.
//! The sleeps are short (10-50ms) but large enough to be robust against
//! macOS / CI scheduler jitter.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use acacia_navigation_core::tiled::{
    NavMeshTile3D, TileCoord, TiledNavMesh3D, TiledNavMeshQuery3D,
};
use acacia_navigation_core::{
    write_tile, FilesystemTileSource, TileRetryPolicy, TileSource, TileSourceError,
    TileStreamingPolicy,
};
use glam::Vec3;
use tempfile::TempDir;

const TILE_SIZE: f32 = 16.0;

/// Build a 3x3 grid of ATIL blobs covering `[0, 48) x [0, 48)` and write
/// them under `<tempdir>/tile_<x>_<z>.atil`. Returns the tempdir handle so
/// the directory stays alive for the test lifetime. Uses hand-authored
/// tiles via [`NavMeshTile3D::from_navmesh`] over a deterministic grid so
/// every (x, z) in 0..3 is populated regardless of the Recast bake's
/// tile-coverage quirks.
fn write_grid_tiles_to_tempdir() -> TempDir {
    let dir = tempfile::tempdir().expect("create tempdir");
    // Build the full grid mesh first, then partition into one tile per
    // coordinate. Matches the layout the FFI test helper produces.
    let parent_mesh = build_grid_navmesh(48);
    for tx in 0..3 {
        for tz in 0..3 {
            let coord = TileCoord::new(tx, tz);
            let tile = NavMeshTile3D::from_navmesh(&parent_mesh, coord, TILE_SIZE);
            assert!(
                tile.polygon_count() > 0,
                "tile {:?} unexpectedly empty",
                coord
            );
            let bytes = write_tile(&tile);
            let path = dir
                .path()
                .join(format!("tile_{}_{}.atil", coord.x, coord.z));
            std::fs::write(&path, bytes).expect("write tile");
        }
    }
    dir
}

/// Hand-built grid mesh: `total_cells x total_cells` walkable quads at y=0
/// covering the rectangle `[0, total_cells) x [0, total_cells)`. Doesn't go
/// through the Recast pipeline, so the polygon count is exact.
fn build_grid_navmesh(total_cells: usize) -> acacia_navigation_core::navmesh::NavMesh3D {
    use acacia_navigation_core::area::AREA_WALKABLE;
    use acacia_navigation_core::bvh::NavBvh;
    use acacia_navigation_core::navmesh::{NavMesh3D, NavMeshPolygon};

    let mut vertices: Vec<Vec3> = Vec::with_capacity((total_cells + 1) * (total_cells + 1));
    for gz in 0..=total_cells {
        for gx in 0..=total_cells {
            vertices.push(Vec3::new(gx as f32, 0.0, gz as f32));
        }
    }
    let stride = total_cells + 1;
    let vidx = |x: usize, z: usize| -> u32 { (z * stride + x) as u32 };
    let pidx = |x: usize, z: usize| -> u32 { (z * total_cells + x) as u32 };
    let mut polys: Vec<NavMeshPolygon> = Vec::with_capacity(total_cells * total_cells);
    let mut areas: Vec<u8> = Vec::with_capacity(total_cells * total_cells);
    for gz in 0..total_cells {
        for gx in 0..total_cells {
            let mut vi = [NavMeshPolygon::SENTINEL; 6];
            vi[0] = vidx(gx, gz);
            vi[1] = vidx(gx + 1, gz);
            vi[2] = vidx(gx + 1, gz + 1);
            vi[3] = vidx(gx, gz + 1);
            let mut ns = [NavMeshPolygon::SENTINEL; 6];
            ns[0] = if gz > 0 {
                pidx(gx, gz - 1)
            } else {
                NavMeshPolygon::SENTINEL
            };
            ns[1] = if gx + 1 < total_cells {
                pidx(gx + 1, gz)
            } else {
                NavMeshPolygon::SENTINEL
            };
            ns[2] = if gz + 1 < total_cells {
                pidx(gx, gz + 1)
            } else {
                NavMeshPolygon::SENTINEL
            };
            ns[3] = if gx > 0 {
                pidx(gx - 1, gz)
            } else {
                NavMeshPolygon::SENTINEL
            };
            polys.push(NavMeshPolygon {
                vertex_indices: vi,
                neighbors: ns,
                vertex_count: 4,
                area: AREA_WALKABLE,
            });
            areas.push(AREA_WALKABLE);
        }
    }
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh3D::new(0);
    mesh.set_for_test(vertices, polys, areas, bvh);
    mesh
}

/// Construct a fresh multi-thread tokio runtime to drive the streaming
/// futures. Two worker threads matches the FFI default and keeps the test
/// noise down.
fn build_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("build tokio runtime")
}

/// Tick the streaming subsystem repeatedly until either the pending count
/// reaches zero or `max_ticks` is exhausted. Returns the accumulated
/// counters across ticks. Wrapped in a single `block_on` so the sleep
/// between ticks is driven by the same runtime context the spawned
/// futures live in.
fn drive_until_idle(
    rt: &tokio::runtime::Runtime,
    tiled: &TiledNavMesh3D,
    max_ticks: usize,
) -> (u32, u32, u32, u32) {
    rt.block_on(async {
        let mut total_loaded = 0_u32;
        let mut total_unloaded = 0_u32;
        let mut total_failed = 0_u32;
        let mut last_pending = 0_u32;
        for _ in 0..max_ticks {
            let r = tiled.tick_streaming(&tokio::runtime::Handle::current());
            total_loaded += r.loaded;
            total_unloaded += r.unloaded;
            total_failed += r.failed;
            last_pending = r.pending;
            if r.pending == 0 {
                return (total_loaded, total_unloaded, last_pending, total_failed);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        (total_loaded, total_unloaded, last_pending, total_failed)
    })
}

struct CountingSource {
    counter: std::sync::Mutex<Vec<TileCoord>>,
}

impl TileSource for CountingSource {
    fn load_tile_bytes(
        &self,
        coord: TileCoord,
    ) -> acacia_navigation_core::tiled_streaming::TileLoadFuture {
        self.counter.lock().unwrap().push(coord);
        Box::pin(async move { Err(TileSourceError::NotFound) })
    }
}

#[path = "tile_streaming/policy.rs"]
mod policy;

#[path = "tile_streaming/concurrency.rs"]
mod concurrency;

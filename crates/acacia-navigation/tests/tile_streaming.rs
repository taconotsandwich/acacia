//! Integration tests for the async tile streaming subsystem
//! ([`acacia_navigation::tiled_streaming`] + the streaming surface on
//! [`acacia_navigation::TiledNavMesh`]).
//!
//! Each test constructs a 3x3 grid of ATIL tile blobs on disk via the
//! tile-aware bake pipeline, configures a [`FilesystemTileSource`] over the
//! tempdir, and drives [`TiledNavMesh::tick_streaming`] under a real tokio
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

use acacia_navigation::tiled::{NavMeshTile, TileCoord, TiledNavMesh, TiledNavMeshQuery};
use acacia_navigation::{
    write_tile, FilesystemTileSource, TileRetryPolicy, TileSource, TileSourceError,
    TileStreamingPolicy,
};
use glam::Vec3;
use tempfile::TempDir;

const TILE_SIZE: f32 = 16.0;

/// Build a 3x3 grid of ATIL blobs covering `[0, 48) x [0, 48)` and write
/// them under `<tempdir>/tile_<x>_<z>.atil`. Returns the tempdir handle so
/// the directory stays alive for the test lifetime. Uses hand-authored
/// tiles via [`NavMeshTile::from_navmesh`] over a deterministic grid so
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
            let tile = NavMeshTile::from_navmesh(&parent_mesh, coord, TILE_SIZE);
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
fn build_grid_navmesh(total_cells: usize) -> acacia_navigation::navmesh::NavMesh {
    use acacia_navigation::area::AREA_WALKABLE;
    use acacia_navigation::bvh::NavBvh;
    use acacia_navigation::navmesh::{NavMesh, NavMeshPolygon};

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
    let mut mesh = NavMesh::new(0);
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
    tiled: &TiledNavMesh,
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

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn tick_streaming_loads_tiles_within_radius() {
    let dir = write_grid_tiles_to_tempdir();
    let tiled = TiledNavMesh::new(TILE_SIZE, 0);
    tiled.set_streaming_source(Arc::new(FilesystemTileSource::new(dir.path())));
    tiled.set_streaming_policy(TileStreamingPolicy {
        // Anchor inside tile (1, 1) — the central tile. A small radius keeps
        // the load set small but still includes the central tile.
        anchor: Vec3::new(24.0, 0.0, 24.0),
        prefetch_radius: 4.0,
        max_loaded_tiles: 16,
        ..Default::default()
    });
    let rt = build_runtime();
    let (loaded, _, pending, failed) = drive_until_idle(&rt, &tiled, 20);
    assert_eq!(failed, 0, "no tile should fail");
    assert_eq!(pending, 0, "no tile should remain pending");
    assert!(loaded >= 1, "central tile must be loaded");
    assert!(
        tiled.is_loaded(TileCoord::new(1, 1)),
        "anchor tile must be resident after streaming"
    );
}

#[test]
fn tick_streaming_unloads_tiles_outside_radius() {
    let dir = write_grid_tiles_to_tempdir();
    let tiled = TiledNavMesh::new(TILE_SIZE, 0);
    // Pre-load all 9 tiles from the same hand-built grid so the count is
    // deterministic regardless of Recast behaviour.
    let parent_mesh = build_grid_navmesh(48);
    for tx in 0..3 {
        for tz in 0..3 {
            let coord = TileCoord::new(tx, tz);
            let tile = NavMeshTile::from_navmesh(&parent_mesh, coord, TILE_SIZE);
            tiled.load_tile(coord, tile);
        }
    }
    assert_eq!(tiled.loaded_tile_count(), 9);

    tiled.set_streaming_source(Arc::new(FilesystemTileSource::new(dir.path())));
    // Move the anchor far away (no in-range tiles), with a tiny budget so the
    // eviction pass drops everything.
    tiled.set_streaming_policy(TileStreamingPolicy {
        anchor: Vec3::new(10_000.0, 0.0, 10_000.0),
        prefetch_radius: 1.0,
        max_loaded_tiles: 0,
        ..Default::default()
    });
    let rt = build_runtime();
    let r = rt.block_on(async { tiled.tick_streaming(&tokio::runtime::Handle::current()) });
    assert_eq!(
        r.unloaded, 9,
        "every tile must be evicted (loaded={})",
        r.loaded
    );
    assert_eq!(tiled.loaded_tile_count(), 0);
}

#[test]
fn tick_streaming_respects_max_loaded_tiles() {
    let dir = write_grid_tiles_to_tempdir();
    let tiled = TiledNavMesh::new(TILE_SIZE, 0);
    tiled.set_streaming_source(Arc::new(FilesystemTileSource::new(dir.path())));
    // Cover the full 3x3 grid: anchor at the centre with a large radius.
    tiled.set_streaming_policy(TileStreamingPolicy {
        anchor: Vec3::new(24.0, 0.0, 24.0),
        prefetch_radius: 40.0,
        max_loaded_tiles: 4,
        ..Default::default()
    });
    let rt = build_runtime();
    let _ = drive_until_idle(&rt, &tiled, 30);
    // With a budget of 4 and 9 in-range tiles, the eviction pass cannot get
    // under budget without dropping in-range tiles, so all 9 stay loaded and
    // the warning fires. (We assert the in-range stays-loaded semantics here;
    // the warning is observable via tracing but not asserted.)
    assert_eq!(tiled.loaded_tile_count(), 9);

    // Now tighten by anchoring close to one tile so only 1 is in-range.
    tiled.set_streaming_policy(TileStreamingPolicy {
        anchor: Vec3::new(24.0, 0.0, 24.0),
        prefetch_radius: 1.0,
        max_loaded_tiles: 4,
        ..Default::default()
    });
    let _ = rt.block_on(async { tiled.tick_streaming(&tokio::runtime::Handle::current()) });
    // After this pass: 1 in-range tile (center), budget 4 -> at most 4 tiles.
    assert!(
        tiled.loaded_tile_count() <= 4,
        "loaded={} should be <= budget=4",
        tiled.loaded_tile_count()
    );
    assert!(
        tiled.is_loaded(TileCoord::new(1, 1)),
        "in-range tile must remain loaded"
    );
}

#[test]
fn tick_streaming_lru_eviction_order() {
    let dir = write_grid_tiles_to_tempdir();
    let tiled = Arc::new(TiledNavMesh::new(TILE_SIZE, 0));
    tiled.set_streaming_source(Arc::new(FilesystemTileSource::new(dir.path())));
    // First pass: load the full 3x3 grid.
    tiled.set_streaming_policy(TileStreamingPolicy {
        anchor: Vec3::new(24.0, 0.0, 24.0),
        prefetch_radius: 40.0,
        max_loaded_tiles: 16,
        ..Default::default()
    });
    let rt = build_runtime();
    let _ = drive_until_idle(&rt, &tiled, 30);
    let loaded_after_first_pass = tiled.loaded_tile_count();
    assert!(
        loaded_after_first_pass >= 5,
        "expected >=5 tiles loaded after the prefetch, got {}",
        loaded_after_first_pass
    );

    // Specifically touch tile (0, 1) via the query interface; that bumps
    // its LRU timestamp ahead of any tile we have not pathfound through.
    let q = TiledNavMeshQuery::new(tiled.clone());
    let _ = q.find_path(
        Vec3::new(4.0, 0.0, 24.0), // inside tile (0, 1)
        Vec3::new(6.0, 0.0, 24.5),
    );

    // Second pass: move anchor far away, drop budget to 2. Eviction must
    // drop the least-recently-accessed tiles first.
    tiled.set_streaming_policy(TileStreamingPolicy {
        anchor: Vec3::new(10_000.0, 0.0, 10_000.0),
        prefetch_radius: 1.0,
        max_loaded_tiles: 2,
        ..Default::default()
    });
    let _ = rt.block_on(async { tiled.tick_streaming(&tokio::runtime::Handle::current()) });
    let loaded_after_eviction: usize = tiled.loaded_tile_count();
    assert!(
        loaded_after_eviction <= 2,
        "eviction must hit the budget, loaded={}",
        loaded_after_eviction
    );
    assert!(
        tiled.is_loaded(TileCoord::new(0, 1)),
        "the recently-touched tile (0,1) must survive eviction"
    );
}

#[test]
fn tick_streaming_filesystem_source_handles_missing_file() {
    // Empty tempdir: every load will return TileSourceError::NotFound.
    let dir = tempfile::tempdir().expect("tempdir");
    let tiled = TiledNavMesh::new(TILE_SIZE, 0);
    tiled.set_streaming_source(Arc::new(FilesystemTileSource::new(dir.path())));
    tiled.set_streaming_policy(TileStreamingPolicy {
        anchor: Vec3::new(8.0, 0.0, 8.0),
        prefetch_radius: 2.0,
        max_loaded_tiles: 4,
        ..Default::default()
    });
    let rt = build_runtime();
    let (loaded, _, pending, failed) = drive_until_idle(&rt, &tiled, 20);
    assert_eq!(loaded, 0, "no tile should load from an empty tile dir");
    assert!(failed >= 1, "missing tile should increment failure counter");
    assert_eq!(pending, 0, "pending must drain even on failures");
}

#[test]
fn tick_streaming_idempotent_when_steady_state() {
    let dir = write_grid_tiles_to_tempdir();
    let tiled = TiledNavMesh::new(TILE_SIZE, 0);
    tiled.set_streaming_source(Arc::new(FilesystemTileSource::new(dir.path())));
    tiled.set_streaming_policy(TileStreamingPolicy {
        anchor: Vec3::new(24.0, 0.0, 24.0),
        prefetch_radius: 4.0,
        max_loaded_tiles: 16,
        ..Default::default()
    });
    let rt = build_runtime();
    let _ = drive_until_idle(&rt, &tiled, 30);
    // Stable state: every tick after now should be a no-op.
    let second = tiled.tick_streaming(rt.handle());
    assert_eq!(second.loaded, 0);
    assert_eq!(second.unloaded, 0);
    assert_eq!(second.pending, 0);
    assert_eq!(second.failed, 0);
}

// ---------------------------------------------------------------------------
// TileSource trait shape: object-safety / Arc<dyn> use
// ---------------------------------------------------------------------------

/// Custom test source that records every coord it was asked to load.
struct CountingSource {
    counter: std::sync::Mutex<Vec<TileCoord>>,
}

impl TileSource for CountingSource {
    fn load_tile_bytes(
        &self,
        coord: TileCoord,
    ) -> acacia_navigation::tiled_streaming::TileLoadFuture {
        self.counter.lock().unwrap().push(coord);
        Box::pin(async move { Err(TileSourceError::NotFound) })
    }
}

#[test]
fn arc_dyn_tile_source_dispatches_through_trait_object() {
    let source: Arc<dyn TileSource> = Arc::new(CountingSource {
        counter: std::sync::Mutex::new(Vec::new()),
    });
    let tiled = TiledNavMesh::new(TILE_SIZE, 0);
    tiled.set_streaming_source(source.clone());
    tiled.set_streaming_policy(TileStreamingPolicy {
        anchor: Vec3::new(24.0, 0.0, 24.0),
        prefetch_radius: 4.0,
        max_loaded_tiles: 4,
        ..Default::default()
    });
    let rt = build_runtime();
    let (_, _, pending, _) = drive_until_idle(&rt, &tiled, 10);
    assert_eq!(pending, 0);
}

// ---------------------------------------------------------------------------
// Negative test: filesystem source still works without any policy
// ---------------------------------------------------------------------------

#[test]
fn filesystem_source_path_resolves_under_tempdir() {
    let dir = write_grid_tiles_to_tempdir();
    let src = FilesystemTileSource::new(dir.path());
    let p: PathBuf = src.path_for(TileCoord::new(0, 0));
    assert!(p.exists(), "tile file should exist at {:?}", p);
}

// ---------------------------------------------------------------------------
// Decode-error test: a file exists but its bytes are not a valid ATIL blob.
// The load attempt should fail (failed += 1), the tile must not be loaded,
// and the navmesh must not panic.
// ---------------------------------------------------------------------------

#[test]
fn tick_streaming_handles_corrupt_bytes() {
    let dir = tempfile::tempdir().expect("tempdir");
    // Plant a file whose bytes are NOT a valid ATIL blob. The decode path
    // reads the magic header, sees it does not match, and returns an
    // error which the streaming subsystem treats as a load failure.
    let bogus_path = dir.path().join("tile_0_0.atil");
    std::fs::write(&bogus_path, b"this is not atil, just junk bytes here").expect("write bogus");

    let tiled = TiledNavMesh::new(TILE_SIZE, 0);
    tiled.set_streaming_source(Arc::new(FilesystemTileSource::new(dir.path())));
    tiled.set_streaming_policy(TileStreamingPolicy {
        // Anchor inside tile (0, 0) so it is the only in-range tile.
        anchor: Vec3::new(8.0, 0.0, 8.0),
        prefetch_radius: 2.0,
        max_loaded_tiles: 4,
        ..Default::default()
    });
    let rt = build_runtime();
    let (loaded, _, pending, failed) = drive_until_idle(&rt, &tiled, 20);
    assert_eq!(loaded, 0, "corrupt tile must not be loaded");
    assert_eq!(pending, 0, "pending must drain even on decode failure");
    assert!(
        failed >= 1,
        "decode failure should increment failed counter"
    );
    assert!(
        !tiled.is_loaded(TileCoord::new(0, 0)),
        "corrupt tile must not be present in the loaded set"
    );
}

// ---------------------------------------------------------------------------
// Concurrent-tick test: many threads calling tick_streaming on the same
// Arc<TiledNavMesh>. The streaming mutex serializes the work; we assert
// no panics, no deadlock, and a consistent final state.
// ---------------------------------------------------------------------------

#[test]
fn tick_streaming_concurrent_ticks_serialize() {
    use std::sync::Barrier;

    let dir = write_grid_tiles_to_tempdir();
    let tiled = Arc::new(TiledNavMesh::new(TILE_SIZE, 0));
    tiled.set_streaming_source(Arc::new(FilesystemTileSource::new(dir.path())));
    tiled.set_streaming_policy(TileStreamingPolicy {
        // Anchor in the centre with a radius wide enough to cover the
        // whole 3x3 grid -- maximises contention on the eviction pass.
        anchor: Vec3::new(24.0, 0.0, 24.0),
        prefetch_radius: 40.0,
        max_loaded_tiles: 16,
        ..Default::default()
    });

    let rt = Arc::new(build_runtime());
    let thread_count = 4_usize;
    let ticks_per_thread = 100_usize;
    let barrier = Arc::new(Barrier::new(thread_count));
    let handles: Vec<_> = (0..thread_count)
        .map(|_| {
            let tiled = tiled.clone();
            let rt = rt.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                let handle = rt.handle().clone();
                for _ in 0..ticks_per_thread {
                    // Each tick acquires the streaming mutex internally.
                    // No panics, no deadlocks: this is the contract under
                    // test.
                    let _ = tiled.tick_streaming(&handle);
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("thread panicked");
    }

    // Drain any leftover pending futures before asserting the steady state.
    let _ = rt.block_on(async {
        for _ in 0..40 {
            let r = tiled.tick_streaming(&tokio::runtime::Handle::current());
            if r.pending == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });

    // Reference run (single-threaded) on a fresh navmesh with the same
    // policy. Both runs should converge on the same loaded tile set.
    let reference = TiledNavMesh::new(TILE_SIZE, 0);
    reference.set_streaming_source(Arc::new(FilesystemTileSource::new(dir.path())));
    reference.set_streaming_policy(TileStreamingPolicy {
        anchor: Vec3::new(24.0, 0.0, 24.0),
        prefetch_radius: 40.0,
        max_loaded_tiles: 16,
        ..Default::default()
    });
    let _ = drive_until_idle(&rt, &reference, 40);

    let mut shared_loaded = tiled.loaded_tiles();
    shared_loaded.sort();
    let mut reference_loaded = reference.loaded_tiles();
    reference_loaded.sort();
    assert_eq!(
        shared_loaded, reference_loaded,
        "concurrent ticks must converge on the same tile set as a single-threaded run"
    );
}

// ---------------------------------------------------------------------------
// excess_in_range surfaces a programmatic budget conflict whenever the
// in-range set exceeds max_loaded_tiles.
// ---------------------------------------------------------------------------

#[test]
fn tick_streaming_reports_excess_in_range_when_budget_too_small() {
    let dir = write_grid_tiles_to_tempdir();
    let tiled = TiledNavMesh::new(TILE_SIZE, 0);
    tiled.set_streaming_source(Arc::new(FilesystemTileSource::new(dir.path())));
    // 9 in-range tiles, budget of 4 -> excess_in_range == 5.
    tiled.set_streaming_policy(TileStreamingPolicy {
        anchor: Vec3::new(24.0, 0.0, 24.0),
        prefetch_radius: 40.0,
        max_loaded_tiles: 4,
        ..Default::default()
    });
    let rt = build_runtime();
    let mut last_excess = 0_u32;
    rt.block_on(async {
        for _ in 0..30 {
            let r = tiled.tick_streaming(&tokio::runtime::Handle::current());
            last_excess = r.excess_in_range;
            if r.pending == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    assert!(
        last_excess >= 1,
        "expected excess_in_range >= 1, got {}",
        last_excess
    );
}

#[test]
fn tick_streaming_reports_zero_excess_in_range_when_budget_fits() {
    let dir = write_grid_tiles_to_tempdir();
    let tiled = TiledNavMesh::new(TILE_SIZE, 0);
    tiled.set_streaming_source(Arc::new(FilesystemTileSource::new(dir.path())));
    tiled.set_streaming_policy(TileStreamingPolicy {
        anchor: Vec3::new(24.0, 0.0, 24.0),
        prefetch_radius: 4.0,
        max_loaded_tiles: 16,
        ..Default::default()
    });
    let rt = build_runtime();
    rt.block_on(async {
        let r = tiled.tick_streaming(&tokio::runtime::Handle::current());
        assert_eq!(
            r.excess_in_range, 0,
            "budget should accommodate the in-range set"
        );
    });
}

// ---------------------------------------------------------------------------
// Retry policy: a flaky source that fails the first N attempts before
// succeeding. The streaming subsystem must eventually load the tile.
// ---------------------------------------------------------------------------

/// TileSource that returns N consecutive `Io` errors per coord before
/// falling through to a wrapped fallback source. Records the per-coord
/// attempt counts so the test can assert the retry path was exercised.
struct FlakySource {
    fallback: Arc<dyn TileSource>,
    fail_first_n: u32,
    attempts: std::sync::Mutex<std::collections::HashMap<TileCoord, u32>>,
}

impl TileSource for FlakySource {
    fn load_tile_bytes(
        &self,
        coord: TileCoord,
    ) -> acacia_navigation::tiled_streaming::TileLoadFuture {
        let count = {
            let mut map = self.attempts.lock().unwrap();
            let entry = map.entry(coord).or_insert(0);
            *entry += 1;
            *entry
        };
        if count <= self.fail_first_n {
            Box::pin(async move {
                Err(TileSourceError::Io(format!(
                    "synthetic flaky failure #{count}"
                )))
            })
        } else {
            self.fallback.load_tile_bytes(coord)
        }
    }
}

#[test]
fn tick_streaming_retries_transient_failures_until_success() {
    let dir = write_grid_tiles_to_tempdir();
    let fallback: Arc<dyn TileSource> = Arc::new(FilesystemTileSource::new(dir.path()));
    let flaky = Arc::new(FlakySource {
        fallback: fallback.clone(),
        fail_first_n: 2, // 2 failures then success
        attempts: std::sync::Mutex::new(std::collections::HashMap::new()),
    });
    let tiled = TiledNavMesh::new(TILE_SIZE, 0);
    tiled.set_streaming_source(flaky.clone());
    tiled.set_streaming_policy(TileStreamingPolicy {
        anchor: Vec3::new(8.0, 0.0, 8.0),
        prefetch_radius: 2.0,
        max_loaded_tiles: 4,
        retry_policy: TileRetryPolicy {
            max_retries: 5,
            initial_backoff_ms: 5,
            backoff_multiplier: 2.0,
            max_backoff_ms: 50,
        },
    });
    let rt = build_runtime();
    let (loaded, _, pending, failed) = drive_until_idle(&rt, &tiled, 60);
    assert!(loaded >= 1, "tile must eventually load after retries");
    assert_eq!(pending, 0);
    // The streaming layer surfaces failures only once retries are
    // exhausted; here the tile succeeds before max_retries, so no failure
    // should be reported.
    assert_eq!(failed, 0, "successful retry must not leave a failed count");
    assert!(
        tiled.is_loaded(TileCoord::new(0, 0)),
        "central tile must be loaded after retries"
    );
}

#[test]
fn tick_streaming_gives_up_after_max_retries() {
    // Source that always fails. With max_retries=2 the streaming subsystem
    // should report exactly one final failure per tile after exhausting
    // attempts.
    let always_fail = Arc::new(CountingSource {
        counter: std::sync::Mutex::new(Vec::new()),
    });
    let tiled = TiledNavMesh::new(TILE_SIZE, 0);
    tiled.set_streaming_source(always_fail.clone());
    tiled.set_streaming_policy(TileStreamingPolicy {
        anchor: Vec3::new(8.0, 0.0, 8.0),
        prefetch_radius: 2.0,
        max_loaded_tiles: 4,
        retry_policy: TileRetryPolicy {
            max_retries: 2,
            initial_backoff_ms: 5,
            backoff_multiplier: 2.0,
            max_backoff_ms: 50,
        },
    });
    let rt = build_runtime();
    let (loaded, _, pending, failed) = drive_until_idle(&rt, &tiled, 60);
    assert_eq!(loaded, 0, "always-fail source must not load any tile");
    assert_eq!(pending, 0, "pending must drain after retries exhausted");
    assert!(failed >= 1, "final failure must be reported");
}

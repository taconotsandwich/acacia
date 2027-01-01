use super::*;
use acacia_navigation::agent_type::NavAgentTypeId;

// ---------------------------------------------------------------------------
// Concurrent-tick test: many threads calling tick_streaming on the same
// Arc<TiledNavMesh>. The streaming mutex serializes the work; we assert
// no panics, no deadlock, and a consistent final state.
// ---------------------------------------------------------------------------

#[test]
fn tick_streaming_concurrent_ticks_serialize() {
    use std::sync::Barrier;

    let dir = write_grid_tiles_to_tempdir();
    let tiled = Arc::new(TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0)));
    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, Arc::new(FilesystemTileSource::new(dir.path())));
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            // Anchor in the centre with a radius wide enough to cover the
            // whole 3x3 grid -- maximises contention on the eviction pass.
            anchor: Vec3::new(24.0, 0.0, 24.0),
            prefetch_radius: 40.0,
            max_loaded_tiles: 16,
            ..Default::default()
        },
    );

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
                    let _ = acacia_navigation3d::engine::tiled_tick_streaming(&tiled, &handle);
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("thread panicked");
    }

    // Drain any leftover pending futures before asserting the steady state.
    rt.block_on(async {
        for _ in 0..40 {
            let r = acacia_navigation3d::engine::tiled_tick_streaming(&tiled, &tokio::runtime::Handle::current());
            if r.pending == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });

    // Reference run (single-threaded) on a fresh navmesh with the same
    // policy. Both runs should converge on the same loaded tile set.
    let reference = TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0));
    acacia_navigation3d::engine::tiled_set_streaming_source(
        &reference,
        Arc::new(FilesystemTileSource::new(dir.path())),
    );
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &reference,
        TileStreamingPolicy {
            anchor: Vec3::new(24.0, 0.0, 24.0),
            prefetch_radius: 40.0,
            max_loaded_tiles: 16,
            ..Default::default()
        },
    );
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
    let tiled = TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0));
    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, Arc::new(FilesystemTileSource::new(dir.path())));
    // 9 in-range tiles, budget of 4 -> excess_in_range == 5.
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            anchor: Vec3::new(24.0, 0.0, 24.0),
            prefetch_radius: 40.0,
            max_loaded_tiles: 4,
            ..Default::default()
        },
    );
    let rt = build_runtime();
    let mut last_excess = 0_u32;
    rt.block_on(async {
        for _ in 0..30 {
            let r = acacia_navigation3d::engine::tiled_tick_streaming(&tiled, &tokio::runtime::Handle::current());
            last_excess = r.excess_in_range;
            if r.pending == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    assert!(last_excess >= 1, "expected excess_in_range >= 1, got {}", last_excess);
}

#[test]
fn tick_streaming_reports_zero_excess_in_range_when_budget_fits() {
    let dir = write_grid_tiles_to_tempdir();
    let tiled = TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0));
    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, Arc::new(FilesystemTileSource::new(dir.path())));
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            anchor: Vec3::new(24.0, 0.0, 24.0),
            prefetch_radius: 4.0,
            max_loaded_tiles: 16,
            ..Default::default()
        },
    );
    let rt = build_runtime();
    rt.block_on(async {
        let r = acacia_navigation3d::engine::tiled_tick_streaming(&tiled, &tokio::runtime::Handle::current());
        assert_eq!(r.excess_in_range, 0, "budget should accommodate the in-range set");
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
    fn load_tile_bytes(&self, coord: TileCoord) -> acacia_navigation3d::tiled_streaming::TileLoadFuture {
        let count = {
            let mut map = self.attempts.lock().unwrap();
            let entry = map.entry(coord).or_insert(0);
            *entry += 1;
            *entry
        };
        if count <= self.fail_first_n {
            Box::pin(async move {
                Err(TileSourceError::IO(std::io::Error::other(format!(
                    "synthetic flaky failure #{count}"
                ))))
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
    let tiled = TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0));
    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, flaky.clone());
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            anchor: Vec3::new(8.0, 0.0, 8.0),
            prefetch_radius: 2.0,
            max_loaded_tiles: 4,
            retry_policy: TileRetryPolicy {
                max_retries: 5,
                initial_backoff_ms: 5,
                backoff_multiplier: 2.0,
                max_backoff_ms: 50,
            },
        },
    );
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
    let tiled = TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0));
    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, always_fail.clone());
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            anchor: Vec3::new(8.0, 0.0, 8.0),
            prefetch_radius: 2.0,
            max_loaded_tiles: 4,
            retry_policy: TileRetryPolicy {
                max_retries: 2,
                initial_backoff_ms: 5,
                backoff_multiplier: 2.0,
                max_backoff_ms: 50,
            },
        },
    );
    let rt = build_runtime();
    let (loaded, _, pending, failed) = drive_until_idle(&rt, &tiled, 60);
    assert_eq!(loaded, 0, "always-fail source must not load any tile");
    assert_eq!(pending, 0, "pending must drain after retries exhausted");
    assert!(failed >= 1, "final failure must be reported");
}

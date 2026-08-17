use super::*;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn tick_streaming_loads_tiles_within_radius() {
    let dir = write_grid_tiles_to_tempdir();
    let tiled = TiledNavMesh3D::new(TILE_SIZE, 0);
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
    let tiled = TiledNavMesh3D::new(TILE_SIZE, 0);
    // Pre-load all 9 tiles from the same hand-built grid so the count is
    // deterministic regardless of Recast behaviour.
    let parent_mesh = build_grid_navmesh(48);
    for tx in 0..3 {
        for tz in 0..3 {
            let coord = TileCoord::new(tx, tz);
            let tile = NavMeshTile3D::from_navmesh(&parent_mesh, coord, TILE_SIZE);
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
    let tiled = TiledNavMesh3D::new(TILE_SIZE, 0);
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
    let tiled = Arc::new(TiledNavMesh3D::new(TILE_SIZE, 0));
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
    let q = TiledNavMeshQuery3D::new(tiled.clone());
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
    let tiled = TiledNavMesh3D::new(TILE_SIZE, 0);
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
    let tiled = TiledNavMesh3D::new(TILE_SIZE, 0);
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

#[test]
fn arc_dyn_tile_source_dispatches_through_trait_object() {
    let source: Arc<dyn TileSource> = Arc::new(CountingSource {
        counter: std::sync::Mutex::new(Vec::new()),
    });
    let tiled = TiledNavMesh3D::new(TILE_SIZE, 0);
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

    let tiled = TiledNavMesh3D::new(TILE_SIZE, 0);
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

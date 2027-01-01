use super::*;
use acacia_core::Vector3;
use acacia_navigation::agent_type::NavAgentTypeId;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn tick_streaming_loads_tiles_within_radius() {
    let dir = write_grid_tiles_to_tempdir();
    let tiled = TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0));
    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, Arc::new(FilesystemTileSource::new(dir.path())));
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            // Anchor inside tile (1, 1) — the central tile. A small radius keeps
            // the load set small but still includes the central tile.
            anchor: Vec3::new(24.0, 0.0, 24.0),
            prefetch_radius: 4.0,
            max_loaded_tiles: 16,
            ..Default::default()
        },
    );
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
    let tiled = TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0));
    // Pre-load all 9 tiles from the same hand-built grid so the count is
    // deterministic regardless of Recast behaviour.
    let parent_mesh = build_grid_nav_mesh(48);
    for tx in 0..3 {
        for tz in 0..3 {
            let coord = TileCoord::new(tx, tz);
            let tile = acacia_navigation3d::engine::tile_from_nav_mesh(&parent_mesh, coord, TILE_SIZE);
            tiled.load_tile(coord, tile);
        }
    }
    assert_eq!(tiled.loaded_tile_count(), 9);

    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, Arc::new(FilesystemTileSource::new(dir.path())));
    // Move the anchor far away (no in-range tiles), with a tiny budget so the
    // eviction pass drops everything.
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            anchor: Vec3::new(10_000.0, 0.0, 10_000.0),
            prefetch_radius: 1.0,
            max_loaded_tiles: 0,
            ..Default::default()
        },
    );
    let rt = build_runtime();
    let r = rt.block_on(async {
        acacia_navigation3d::engine::tiled_tick_streaming(&tiled, &tokio::runtime::Handle::current())
    });
    assert_eq!(r.unloaded, 9, "every tile must be evicted (loaded={})", r.loaded);
    assert_eq!(tiled.loaded_tile_count(), 0);
}

#[test]
fn tick_streaming_respects_max_loaded_tiles() {
    let dir = write_grid_tiles_to_tempdir();
    let tiled = TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0));
    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, Arc::new(FilesystemTileSource::new(dir.path())));
    // Cover the full 3x3 grid: anchor at the centre with a large radius.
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
    let _ = drive_until_idle(&rt, &tiled, 30);
    // With a budget of 4 and 9 in-range tiles, the eviction pass cannot get
    // under budget without dropping in-range tiles, so all 9 stay loaded and
    // the warning fires. (We assert the in-range stays-loaded semantics here;
    // the warning is observable via tracing but not asserted.)
    assert_eq!(tiled.loaded_tile_count(), 9);

    // Now tighten by anchoring close to one tile so only 1 is in-range.
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            anchor: Vec3::new(24.0, 0.0, 24.0),
            prefetch_radius: 1.0,
            max_loaded_tiles: 4,
            ..Default::default()
        },
    );
    let _ = rt.block_on(async {
        acacia_navigation3d::engine::tiled_tick_streaming(&tiled, &tokio::runtime::Handle::current())
    });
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
    let tiled = Arc::new(TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0)));
    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, Arc::new(FilesystemTileSource::new(dir.path())));
    // First pass: load the full 3x3 grid.
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            anchor: Vec3::new(24.0, 0.0, 24.0),
            prefetch_radius: 40.0,
            max_loaded_tiles: 16,
            ..Default::default()
        },
    );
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
        Vector3::new(4.0, 0.0, 24.0), // inside tile (0, 1)
        Vector3::new(6.0, 0.0, 24.5),
    );

    // Second pass: move anchor far away, drop budget to 2. Eviction must
    // drop the least-recently-accessed tiles first.
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            anchor: Vec3::new(10_000.0, 0.0, 10_000.0),
            prefetch_radius: 1.0,
            max_loaded_tiles: 2,
            ..Default::default()
        },
    );
    let _ = rt.block_on(async {
        acacia_navigation3d::engine::tiled_tick_streaming(&tiled, &tokio::runtime::Handle::current())
    });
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
    let tiled = TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0));
    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, Arc::new(FilesystemTileSource::new(dir.path())));
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            anchor: Vec3::new(8.0, 0.0, 8.0),
            prefetch_radius: 2.0,
            max_loaded_tiles: 4,
            ..Default::default()
        },
    );
    let rt = build_runtime();
    let (loaded, _, pending, failed) = drive_until_idle(&rt, &tiled, 20);
    assert_eq!(loaded, 0, "no tile should load from an empty tile dir");
    assert!(failed >= 1, "missing tile should increment failure counter");
    assert_eq!(pending, 0, "pending must drain even on failures");
}

#[test]
fn tick_streaming_idempotent_when_steady_state() {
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
    let _ = drive_until_idle(&rt, &tiled, 30);
    // Stable state: every tick after now should be a no-op.
    let second = acacia_navigation3d::engine::tiled_tick_streaming(&tiled, rt.handle());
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
    let tiled = TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0));
    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, source.clone());
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            anchor: Vec3::new(24.0, 0.0, 24.0),
            prefetch_radius: 4.0,
            max_loaded_tiles: 4,
            ..Default::default()
        },
    );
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
    assert_eq!(src.tile_directory(), dir.path());
    assert_eq!(src.name_pattern(), None);
    let rt = build_runtime();
    let bytes = rt
        .block_on(src.load_tile_bytes(TileCoord::new(0, 0)))
        .expect("tile file should load from tempdir");
    assert!(!bytes.is_empty());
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

    let tiled = TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0));
    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, Arc::new(FilesystemTileSource::new(dir.path())));
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            // Anchor inside tile (0, 0) so it is the only in-range tile.
            anchor: Vec3::new(8.0, 0.0, 8.0),
            prefetch_radius: 2.0,
            max_loaded_tiles: 4,
            ..Default::default()
        },
    );
    let rt = build_runtime();
    let (loaded, _, pending, failed) = drive_until_idle(&rt, &tiled, 20);
    assert_eq!(loaded, 0, "corrupt tile must not be loaded");
    assert_eq!(pending, 0, "pending must drain even on decode failure");
    assert!(failed >= 1, "decode failure should increment failed counter");
    assert!(
        !tiled.is_loaded(TileCoord::new(0, 0)),
        "corrupt tile must not be present in the loaded set"
    );
}

fn capture_warn_messages<R>(run: impl FnOnce() -> R) -> (R, Vec<String>) {
    use std::cell::RefCell;
    use std::sync::Once;

    thread_local! {
        static CAPTURED: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    }

    struct WarnLogs;

    impl tracing::Subscriber for WarnLogs {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            if *event.metadata().level() != tracing::Level::WARN {
                return;
            }
            struct Message(String);
            impl tracing::field::Visit for Message {
                fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                    if field.name() == "message" {
                        self.0 = format!("{value:?}");
                    }
                }
            }
            CAPTURED.with_borrow_mut(|captured| {
                if let Some(captured) = captured {
                    let mut message = Message(String::new());
                    event.record(&mut message);
                    captured.push(message.0);
                }
            });
        }

        fn enter(&self, _: &tracing::span::Id) {}

        fn exit(&self, _: &tracing::span::Id) {}
    }

    struct ResetGuard;
    impl Drop for ResetGuard {
        fn drop(&mut self) {
            CAPTURED.set(None);
        }
    }

    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let _ = tracing::subscriber::set_global_default(WarnLogs);
    });

    CAPTURED.set(Some(Vec::new()));
    let _guard = ResetGuard;
    let out = run();
    let logs = CAPTURED.take().unwrap_or_default();
    (out, logs)
}

#[test]
fn tick_streaming_warns_only_when_in_range_exceeds_budget() {
    let dir = write_grid_tiles_to_tempdir();
    let tiled = TiledNavMesh::new(TILE_SIZE, NavAgentTypeId::new(0));
    let parent_mesh = build_grid_nav_mesh(48);
    for tx in 0..3 {
        for tz in 0..3 {
            let coord = TileCoord::new(tx, tz);
            tiled.load_tile(
                coord,
                acacia_navigation3d::engine::tile_from_nav_mesh(&parent_mesh, coord, TILE_SIZE),
            );
        }
    }
    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, Arc::new(FilesystemTileSource::new(dir.path())));
    let rt = build_runtime();

    // 9 tiles loaded and all 9 are in range, exceeding max_loaded_tiles = 4.
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            anchor: Vec3::new(24.0, 0.0, 24.0),
            prefetch_radius: 12.0,
            max_loaded_tiles: 4,
            ..Default::default()
        },
    );
    let (over_budget_tick, over_budget_warns) = capture_warn_messages(|| {
        rt.block_on(async {
            acacia_navigation3d::engine::tiled_tick_streaming(&tiled, &tokio::runtime::Handle::current())
        })
    });
    assert_eq!(over_budget_tick.excess_in_range, 5);
    assert!(
        over_budget_warns
            .iter()
            .any(|msg| msg.contains("in-range tiles exceed max_loaded_tiles budget")),
        "expected budget warning when in_range (9) > budget (4), got {over_budget_warns:?}"
    );

    // 9 tiles still loaded, but anchoring on the corner (16, 16) with radius 1
    // keeps exactly 4 tiles in range, matching max_loaded_tiles = 4 without warning.
    acacia_navigation3d::engine::tiled_set_streaming_policy(
        &tiled,
        TileStreamingPolicy {
            anchor: Vec3::new(16.0, 0.0, 16.0),
            prefetch_radius: 1.0,
            max_loaded_tiles: 4,
            ..Default::default()
        },
    );
    let (exact_budget_tick, exact_budget_warns) = capture_warn_messages(|| {
        rt.block_on(async {
            acacia_navigation3d::engine::tiled_tick_streaming(&tiled, &tokio::runtime::Handle::current())
        })
    });
    assert_eq!(exact_budget_tick.excess_in_range, 0);
    assert_eq!(exact_budget_tick.unloaded, 5);
    assert_eq!(tiled.loaded_tile_count(), 4);
    assert!(
        !exact_budget_warns
            .iter()
            .any(|msg| msg.contains("in-range tiles exceed max_loaded_tiles budget")),
        "unexpected budget warning when in_range (4) == budget (4), got {exact_budget_warns:?}"
    );
}

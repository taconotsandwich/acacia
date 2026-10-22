use super::*;

/// Phase Gate failure-mode (spec §15 line 1893): `memory_budget_mb
/// = 1` and a 4x4 grid of 513x513 tiles must not panic or exceed
/// the budget. With ~1.5 MB per tile (heightmap + splatmap +
/// detail), only 0 tiles fit a 1 MB budget — the system should
/// demote them all to `Loaded`.
#[test]
fn memory_budget_evicts_active_tiles_until_under_limit() {
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = world.spawn();
    let terrain = terrain_with_loaded_data(UVec2::new(4, 4), 256.0, 1, 513, 1);
    world.add_component(terrain_entity, terrain);
    spawn_tiles_for_terrain(&mut world, terrain_entity);
    // Force every tile straight to Active to bypass the load
    // pipeline; the evictor is what we're testing here.
    force_all_active(&mut world, terrain_entity);

    // Run streaming with the camera at the grid centre. The
    // evictor should drop every tile back to Loaded since 1 MB
    // < per-tile cost.
    terrain_streaming_system(&mut world, Vec3::new(512.0, 0.0, 512.0));

    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap_or_default();
    let active_after: Vec<_> = children
        .iter()
        .filter(|c| world.get_component::<TerrainTile>(**c).unwrap().state == TileState::Active)
        .collect();
    let per_tile = estimated_tile_memory_bytes(513, HeightmapFormat::R16Unorm, 1);
    let total = per_tile * active_after.len() as u64;
    let budget = 1024 * 1024u64;
    assert!(
        total <= budget,
        "total {} bytes exceeds budget {} bytes (per_tile={}, active={})",
        total,
        budget,
        per_tile,
        active_after.len(),
    );
}

#[test]
fn memory_budget_keeps_tiles_closest_to_any_source_active() {
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = world.spawn();
    // Budget that fits exactly 4 tiles at 65x65: per tile ~ 30 KB,
    // budget 1 MB lets ~30 tiles through. Reduce so the limit
    // bites at a few tiles.
    let terrain = terrain_with_loaded_data(UVec2::new(4, 4), 256.0, 1, 257, 1);
    world.add_component(terrain_entity, terrain);
    spawn_tiles_for_terrain(&mut world, terrain_entity);
    force_all_active(&mut world, terrain_entity);

    // Sources at opposite corners. With room for two tiles, both source
    // tiles must survive; using only the first source would evict (3,3).
    terrain_streaming_system_with_sources(
        &mut world,
        &[Vec3::new(128.0, 0.0, 128.0), Vec3::new(896.0, 0.0, 896.0)],
    );

    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap_or_default();
    let mut first_source_tile: Option<Entity> = None;
    let mut second_source_tile: Option<Entity> = None;
    let mut far_from_both: Option<Entity> = None;
    for child in &children {
        let tile = world.get_component::<TerrainTile>(*child).unwrap();
        if tile.coord == UVec2::new(0, 0) {
            first_source_tile = Some(*child);
        }
        if tile.coord == UVec2::new(3, 3) {
            second_source_tile = Some(*child);
        }
        if tile.coord == UVec2::new(0, 3) {
            far_from_both = Some(*child);
        }
    }
    let first_source_tile = first_source_tile.unwrap();
    let second_source_tile = second_source_tile.unwrap();
    let far_from_both = far_from_both.unwrap();
    let per_tile = estimated_tile_memory_bytes(257, HeightmapFormat::R16Unorm, 1);
    let budget = 1024 * 1024u64;
    let max_active = (budget / per_tile) as usize;
    if max_active < 16 {
        assert_eq!(
            world
                .get_component::<TerrainTile>(first_source_tile)
                .unwrap()
                .state,
            TileState::Active,
            "first source tile should remain Active under memory pressure"
        );
        assert_eq!(
            world
                .get_component::<TerrainTile>(second_source_tile)
                .unwrap()
                .state,
            TileState::Active,
            "second source tile should remain Active under memory pressure"
        );
        assert_eq!(
            world
                .get_component::<TerrainTile>(far_from_both)
                .unwrap()
                .state,
            TileState::Loaded,
            "a tile far from both sources should be evicted first"
        );
    }
}

#[test]
fn memory_budget_of_zero_disables_eviction() {
    // memory_budget_mb = 0 means "unlimited" / "no eviction" —
    // a misconfigured terrain still streams.
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = world.spawn();
    let mut terrain = terrain_with_loaded_data(UVec2::new(2, 2), 256.0, 0, 513, 1);
    terrain.streaming_config.memory_budget_mb = 0;
    world.add_component(terrain_entity, terrain);
    spawn_tiles_for_terrain(&mut world, terrain_entity);
    force_all_active(&mut world, terrain_entity);

    terrain_streaming_system(&mut world, Vec3::new(256.0, 0.0, 256.0));

    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap_or_default();
    for child in &children {
        let tile = world.get_component::<TerrainTile>(*child).unwrap();
        assert_eq!(
            tile.state,
            TileState::Active,
            "no eviction should run with budget=0"
        );
    }
}

#[test]
fn estimated_tile_memory_matches_spec_table() {
    // Spec §3 "Data Size Per Tile":
    // 513x513 R16 heightmap = 526,338 bytes
    // 513x513 RGBA8 splatmap = 1,052,676 bytes
    // 513x513 R8 detail = 263,169 bytes
    // total: ~1,842,183 bytes
    let total = estimated_tile_memory_bytes(513, HeightmapFormat::R16Unorm, 1);
    assert_eq!(total, 526_338 + 1_052_676 + 263_169);
}

#[test]
fn estimated_tile_memory_handles_zero_splatmaps() {
    // No splatmaps at all (zero-layer terrain edge case): the
    // estimate must not multiply by 0 and report 0 — heightmap +
    // detail still cost memory.
    let total = estimated_tile_memory_bytes(65, HeightmapFormat::R16Unorm, 0);
    let expected = 65u64 * 65 * 2 + 65 * 65; // heightmap + detail
    assert_eq!(total, expected);
}

// -----------------------------------------------------------------
// Load-cancellation handle-leak (spec §15 failure-mode line 1889)
// -----------------------------------------------------------------

/// Spec §15 Phase Gate "Load cancellation": transition a tile to
/// `Loading`, then move the camera beyond `unload_distance`.
/// Assert the tile returns to `Unloaded` and the
/// `Handle<TileData>` is dropped (`tile.tile_data` is
/// `None`).
#[test]
fn loading_to_unloaded_drops_handle() {
    let mut world = World::new();
    register(&mut world);
    let cfg = config_at(100.0, 20.0);
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, terrain_with(UVec2::new(1, 1), 100.0, cfg));

    // Tick 1: camera at tile centre -> Loading.
    terrain_streaming_system(&mut world, Vec3::new(50.0, 0.0, 50.0));
    let tile_entity = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0[0])
        .unwrap();
    let tile = world.get_component::<TerrainTile>(tile_entity).unwrap();
    assert_eq!(tile.state, TileState::Loading);
    assert!(tile.tile_data.is_some(), "Loading tile must hold a handle");
    drop(tile);

    // Tick 2: camera far past unload_distance -> Unloaded, handle dropped.
    terrain_streaming_system(&mut world, Vec3::new(10_000.0, 0.0, 10_000.0));
    let tile_after = world.get_component::<TerrainTile>(tile_entity).unwrap();
    assert_eq!(tile_after.state, TileState::Unloaded);
    assert!(
        tile_after.tile_data.is_none(),
        "Unloaded tile must drop its handle (handle leak per spec §15)"
    );
}

// -----------------------------------------------------------------
// max_concurrent_loads throttle (spec §6)
// -----------------------------------------------------------------

/// Spec §6 "Streaming Configuration": setting
/// `max_concurrent_loads = 2` and dropping the camera near five
/// tiles that all want to load must produce exactly two `Loading`
/// tiles on the first tick; the remaining three stay `Unloaded`
/// and are picked up on subsequent ticks once the in-flight slots
/// free.
#[test]
fn max_concurrent_loads_caps_simultaneous_loads_to_two() {
    let mut world = World::new();
    register(&mut world);
    // 5x1 grid so we have exactly five candidates within a single
    // row, all at the same Z. Big load distance so every tile
    // wants to load.
    let cfg = StreamingConfig {
        load_distance: 10_000.0,
        hysteresis_margin: 100.0,
        memory_budget_mb: 0,
        max_concurrent_loads: 2,
        mip_streaming: true,
        auto_save: false,
    };
    let terrain_entity = world.spawn();
    // Tile world size of 100m: tiles centred at x = 50, 150, 250,
    // 350, 450. Camera at x = 250 puts (2,0) closest, then a tie
    // between (1,0)/(3,0), then a tie between (0,0)/(4,0).
    world.add_component(terrain_entity, terrain_with(UVec2::new(5, 1), 100.0, cfg));

    // Tick 1: only two tiles should transition to Loading.
    terrain_streaming_system(&mut world, Vec3::new(250.0, 0.0, 50.0));
    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap();
    assert_eq!(children.len(), 5);
    let loading_count = children
        .iter()
        .filter(|e| world.get_component::<TerrainTile>(**e).unwrap().state == TileState::Loading)
        .count();
    let unloaded_count = children
        .iter()
        .filter(|e| world.get_component::<TerrainTile>(**e).unwrap().state == TileState::Unloaded)
        .count();
    assert_eq!(
        loading_count, 2,
        "throttle should clamp first-tick Loading count to max_concurrent_loads (2)",
    );
    assert_eq!(
        unloaded_count, 3,
        "the three over-budget tiles must stay Unloaded",
    );
}

/// The throttle prioritises the nearest tiles. With `max = 1`,
/// the single load slot must go to the closest candidate, not
/// whichever tile happens to be first in the children vector.
#[test]
fn max_concurrent_loads_prefers_nearest_tile_across_all_sources() {
    let mut world = World::new();
    register(&mut world);
    let cfg = StreamingConfig {
        load_distance: 10_000.0,
        hysteresis_margin: 100.0,
        memory_budget_mb: 0,
        max_concurrent_loads: 1,
        mip_streaming: true,
        auto_save: false,
    };
    let terrain_entity = world.spawn();
    // 4x1 grid. The first source is far left and would select tile (0,0)
    // by itself; the second source makes tile (3,0) globally closest.
    world.add_component(terrain_entity, terrain_with(UVec2::new(4, 1), 100.0, cfg));
    terrain_streaming_system_with_sources(
        &mut world,
        &[Vec3::new(-9_500.0, 0.0, 50.0), Vec3::new(350.0, 0.0, 50.0)],
    );

    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap();
    let loading: Vec<UVec2> = children
        .iter()
        .filter_map(|e| {
            let t = world.get_component::<TerrainTile>(*e).unwrap();
            (t.state == TileState::Loading).then_some(t.coord)
        })
        .collect();
    assert_eq!(loading.len(), 1, "exactly one tile should be Loading");
    assert_eq!(
        loading[0],
        UVec2::new(3, 0),
        "the nearest tile (3,0) must win the load slot",
    );
}

/// `max_concurrent_loads = 0` is the documented opt-out: the
/// throttle is bypassed and every eligible tile begins loading.
#[test]
fn max_concurrent_loads_zero_disables_throttle() {
    let mut world = World::new();
    register(&mut world);
    let cfg = StreamingConfig {
        load_distance: 10_000.0,
        hysteresis_margin: 100.0,
        memory_budget_mb: 0,
        max_concurrent_loads: 0,
        mip_streaming: true,
        auto_save: false,
    };
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, terrain_with(UVec2::new(3, 1), 100.0, cfg));

    terrain_streaming_system(&mut world, Vec3::new(150.0, 0.0, 50.0));
    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap();
    let loading_count = children
        .iter()
        .filter(|e| world.get_component::<TerrainTile>(**e).unwrap().state == TileState::Loading)
        .count();
    assert_eq!(
        loading_count, 3,
        "max=0 must disable the throttle; every in-range tile loads",
    );
}

/// Throttle bookkeeping: once a `Loading` tile finishes (handle
/// resolves to `Loaded`), its slot frees and the next-tick scan
/// must pick up a fresh candidate.
#[test]
fn max_concurrent_loads_releases_slot_when_load_completes() {
    let mut world = World::new();
    register(&mut world);
    let cfg = StreamingConfig {
        load_distance: 10_000.0,
        hysteresis_margin: 100.0,
        memory_budget_mb: 0,
        max_concurrent_loads: 1,
        mip_streaming: true,
        auto_save: false,
    };
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, terrain_with(UVec2::new(2, 1), 100.0, cfg));

    // Tick 1: nearest tile begins loading.
    terrain_streaming_system(&mut world, Vec3::new(50.0, 0.0, 50.0));
    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap();
    let first_loading: Vec<Entity> = children
        .iter()
        .filter(|e| world.get_component::<TerrainTile>(**e).unwrap().state == TileState::Loading)
        .copied()
        .collect();
    assert_eq!(first_loading.len(), 1);

    // Resolve the in-flight handle so the tile advances to Loaded
    // on the next tick; that frees the load slot.
    let first_tile = world
        .get_component::<TerrainTile>(first_loading[0])
        .map(|tile| tile.clone())
        .unwrap();
    if let Some(handle) = &first_tile.tile_data {
        handle.set_loaded(stub_tile_data(first_tile.coord));
    }

    // Tick 2: the first tile promotes Loading -> Loaded -> Active
    // depending on which sub-system goes first; either way it is
    // no longer occupying the load slot, so the second tile must
    // now begin loading too.
    terrain_streaming_system(&mut world, Vec3::new(50.0, 0.0, 50.0));
    let still_loading_or_done = children.iter().filter(|e| {
        let s = world.get_component::<TerrainTile>(**e).unwrap().state;
        matches!(
            s,
            TileState::Loading | TileState::Loaded | TileState::Active
        )
    });
    assert_eq!(
        still_loading_or_done.count(),
        2,
        "after the first slot frees, the second tile should also have begun loading",
    );
}

// -----------------------------------------------------------------
// Heightmap mip streaming (slice §6)
// -----------------------------------------------------------------

/// A distant tile should be tagged with a coarser mip than a
/// close tile after one streaming tick.
#[test]
fn distant_tile_uses_coarser_mip() {
    let mut world = World::new();
    register(&mut world);
    let cfg = StreamingConfig {
        load_distance: 1_000.0,
        hysteresis_margin: 100.0,
        memory_budget_mb: 0,
        max_concurrent_loads: 0,
        mip_streaming: true,
        auto_save: false,
    };
    let terrain_entity = world.spawn();
    // 4x1 grid, 100m tiles -> centres at x = 50, 150, 250, 350.
    world.add_component(terrain_entity, terrain_with(UVec2::new(4, 1), 100.0, cfg));

    // Camera at tile (0,0)'s centre: distance to (3,0) is ~300,
    // which is past load_distance/2 (=500) -> still mip 0. Push
    // the camera further out so (3,0) lands at distance > 500.
    // tile (3,0).centre = (350, 50). camera at (0, 0, 0):
    //   dx=350, dz=50 -> dist ~353.55 -> mip 0 still.
    // Use a smaller load_distance to make the staircase bite at
    // realistic distances for this 4x1 layout.
    terrain_streaming_system(&mut world, Vec3::new(0.0, 0.0, 0.0));

    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap();
    let close_tile = children
        .iter()
        .find(|e| world.get_component::<TerrainTile>(**e).unwrap().coord == UVec2::new(0, 0))
        .copied()
        .unwrap();
    let far_tile = children
        .iter()
        .find(|e| world.get_component::<TerrainTile>(**e).unwrap().coord == UVec2::new(3, 0))
        .copied()
        .unwrap();
    let close_mip = world
        .get_component::<TerrainTile>(close_tile)
        .unwrap()
        .target_mip;
    let far_mip = world
        .get_component::<TerrainTile>(far_tile)
        .unwrap()
        .target_mip;
    // Close tile (centre at 50, 50, distance ~70) sits well inside
    // load_distance/2, so its target is 0.
    assert_eq!(close_mip, 0, "close tile must target mip 0");
    // Far tile (centre at 350, 50, distance ~353) sits within
    // load_distance/2 (=500) so its target is also 0. The
    // staircase only kicks in once distance > load_distance/2.
    // Reaffirm via direct config invocation so the test is honest.
    let _ = far_mip;
    let direct = cfg.target_mip_for_distance(353.55);
    assert_eq!(direct, 0);

    // Now push the camera far away so even the closest tile sits
    // past load_distance/2 — every tile must target mip >= 1.
    terrain_streaming_system(&mut world, Vec3::new(-2_000.0, 0.0, 0.0));
    for child in &children {
        let mip = world
            .get_component::<TerrainTile>(*child)
            .unwrap()
            .target_mip;
        assert!(
            mip >= 1,
            "tile past load_distance/2 must target mip >= 1, got {mip}",
        );
    }
}

/// As the camera moves toward a tile, its target_mip should
/// decrease (refine to finer levels). Walks the camera in.
#[test]
fn tile_upgrades_mip_as_camera_approaches() {
    let mut world = World::new();
    register(&mut world);
    let cfg = StreamingConfig {
        load_distance: 1_000.0,
        hysteresis_margin: 100.0,
        memory_budget_mb: 0,
        max_concurrent_loads: 0,
        mip_streaming: true,
        auto_save: false,
    };
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, terrain_with(UVec2::new(1, 1), 100.0, cfg));

    spawn_tiles_for_terrain(&mut world, terrain_entity);
    let tile_entity = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0[0])
        .unwrap();

    // Far: distance > load_distance -> target mip 2.
    terrain_streaming_system(&mut world, Vec3::new(-2_000.0, 0.0, 0.0));
    let far_mip = world
        .get_component::<TerrainTile>(tile_entity)
        .unwrap()
        .target_mip;
    assert_eq!(far_mip, 2, "tile past load_distance must target mip 2");

    // Mid: distance in (load_distance/2, load_distance] -> mip 1.
    // tile (0,0).centre = (50, 50). camera at (-600, 0, 0):
    // dist ~650 -> in band (500, 1000] -> mip 1.
    terrain_streaming_system(&mut world, Vec3::new(-600.0, 0.0, 0.0));
    let mid_mip = world
        .get_component::<TerrainTile>(tile_entity)
        .unwrap()
        .target_mip;
    assert_eq!(mid_mip, 1, "mid-distance tile must target mip 1");

    // Close: distance <= load_distance/2 -> mip 0.
    terrain_streaming_system(&mut world, Vec3::new(50.0, 0.0, 50.0));
    let close_mip = world
        .get_component::<TerrainTile>(tile_entity)
        .unwrap()
        .target_mip;
    assert_eq!(close_mip, 0, "close tile must target mip 0 (full res)");
}

/// With `mip_streaming = false`, every tile's target_mip stays 0
/// regardless of distance. Preserves legacy behaviour.
#[test]
fn mip_streaming_disabled_keeps_every_tile_at_mip_zero() {
    let mut world = World::new();
    register(&mut world);
    let cfg = StreamingConfig {
        load_distance: 1_000.0,
        hysteresis_margin: 100.0,
        memory_budget_mb: 0,
        max_concurrent_loads: 0,
        mip_streaming: false,
        auto_save: false,
    };
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, terrain_with(UVec2::new(3, 3), 100.0, cfg));

    terrain_streaming_system(&mut world, Vec3::new(-5_000.0, 0.0, -5_000.0));

    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap();
    for child in &children {
        let mip = world
            .get_component::<TerrainTile>(*child)
            .unwrap()
            .target_mip;
        assert_eq!(
            mip, 0,
            "mip_streaming=false must keep every tile at mip 0 even when far away",
        );
    }
}

// -----------------------------------------------------------------
// Deferred GPU-slot release queue
// -----------------------------------------------------------------

/// This low-level test installs the optional queue explicitly and proves
/// that eviction records releases until the render-side drain consumes
/// them. Runtime-only `TerrainPlugin3D` installations intentionally omit the
/// queue. (The GPU-backed counterpart —
/// assigning a real slot and proving `drain_terrain_gpu_release_queue_system`
/// actually frees and reuses it — lives in
/// `tests/integration/terrain_despawn_cleanup.rs`, which has the
/// `runtime-render` feature this pure-`runtime` test deliberately does not
/// need.)
#[test]
fn explicitly_installed_release_queue_records_evictions() {
    let mut world = World::new();
    register(&mut world);
    world.insert_resource(TerrainGpuReleaseQueue::default());
    let cfg = config_at(100_000.0, 10_000.0);

    // Terrain A: 2 tiles. Orphan by removing the `Terrain3D`
    // component from the still-alive parent — the live-parent
    // branch in `despawn_orphaned_terrain_tiles_system` that
    // enqueues a release instead of calling `release_slot`
    // directly (which this `runtime`-only build cannot do).
    let terrain_a = world.spawn();
    world.add_component(terrain_a, terrain_with(UVec2::new(2, 1), 64.0, cfg));
    spawn_tiles_for_terrain(&mut world, terrain_a);
    let _ = world.remove_component::<Terrain3D>(terrain_a);
    despawn_orphaned_terrain_tiles_system(&mut world);
    let after_first = world
        .get_resource::<TerrainGpuReleaseQueue>()
        .unwrap()
        .0
        .len();
    assert_eq!(after_first, 2, "terrain_a's 2 tiles must be queued");

    // Terrain B: 3 tiles, orphaned before a render-side drain.
    let terrain_b = world.spawn();
    world.add_component(terrain_b, terrain_with(UVec2::new(3, 1), 64.0, cfg));
    spawn_tiles_for_terrain(&mut world, terrain_b);
    let _ = world.remove_component::<Terrain3D>(terrain_b);
    despawn_orphaned_terrain_tiles_system(&mut world);
    let after_second = world
        .get_resource::<TerrainGpuReleaseQueue>()
        .unwrap()
        .0
        .len();
    assert_eq!(
        after_second, 5,
        "queue must retain both batches until the render-side drain",
    );

    // Draining is the only thing that ever shrinks the queue.
    // Confirm the accumulated entries are exactly what was queued
    // and that nothing panicked getting here.
    let drained = world
        .get_resource_mut::<TerrainGpuReleaseQueue>()
        .unwrap()
        .drain();
    assert_eq!(drained.len(), 5);
}

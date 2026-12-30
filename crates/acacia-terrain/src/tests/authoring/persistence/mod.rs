use super::*;
use crate::components::StreamingConfig;
use crate::data::TerrainTileData;
use crate::hole_mask::HoleMask;
use crate::tile_loader::payload::decode_tile;
use acacia_core::AssetId;
use acacia_core::HeightmapFormat;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_loader::Handle;

fn register(world: &mut World) {
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
}

fn small_terrain_data(prefix: String) -> TerrainData {
    TerrainData {
        grid_size: UVec2::new(2, 1),
        tile_world_size: 64.0,
        height_range: (0.0, 10.0),
        heightmap_resolution: 4,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: 4,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_filter: acacia_ecs::CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        },
        tiles: std::collections::BTreeMap::new(),
        tile_path_prefix: prefix,
    }
}

fn small_tile(coord: UVec2, fill: u16) -> TerrainTileData {
    let resolution: u32 = 4;
    let mut heightmap = Vec::with_capacity((resolution * resolution) as usize * 2);
    for _ in 0..(resolution * resolution) {
        heightmap.extend_from_slice(&fill.to_le_bytes());
    }
    let mut tile = TerrainTileData {
        coord,
        heightmap,
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        // `encode_tile` checks `detail_density.len() == res*res`.
        // Build a matching-length zero buffer so the encode
        // succeeds — synthesised tiles in the runtime always have
        // a populated density buffer; the empty `Vec::new()` is
        // an artefact of incomplete test fixtures elsewhere.
        detail_density: vec![0u8; (resolution * resolution) as usize],
        normal_map: Vec::new(),
    };
    rebuild_derived_tile_data(&mut tile, HeightmapFormat::R16Unorm, (0.0, 10.0), 64.0).expect("derive fixture data");
    tile
}

fn spawn_active_tile(
    world: &mut World,
    parent: Entity,
    coord: UVec2,
    tile_data: TerrainTileData,
    latched: bool,
) -> Entity {
    let child = world.spawn();
    let handle = Handle::<TerrainTileData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, tile_data);
    world.add_component(
        child,
        TerrainTile {
            coord,
            state: TileState::Active,
            tile_data: Some(handle),
            dirty_region: None,
            pending_collider_rebuild: latched,
            pending_save: latched,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(child, Parent(parent));
    child
}

fn spawn_terrain(world: &mut World, prefix: String, auto_save: bool) -> Entity {
    let entity = world.spawn();
    let data_handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&data_handle);
    acacia_loader::engine::handle_set_loaded(&data_handle, small_terrain_data(prefix));
    let config = StreamingConfig {
        auto_save,
        ..StreamingConfig::default()
    };
    world.add_component(
        entity,
        Terrain3D {
            terrain_data: data_handle,
            grid_size: UVec2::new(2, 1),
            tile_world_size: 64.0,
            world_origin_xz: glam::Vec2::ZERO,
            streaming_config: config,
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        },
    );
    entity
}

/// Wait for at most `timeout_ms` for `path` to exist on disk.
/// Used by tests that observe a fire-and-forget background write.
fn wait_for_path(path: &Path, timeout_ms: u64) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    loop {
        if path.exists() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Drain every in-flight background write so the test can read
/// the final disk state without sleeping. No-op when the
/// `PersistWorkers` resource has not been installed yet (no
/// stroke ever fired).
fn join_all_writes(world: &mut World) {
    if let Some(mut workers) = world.get_resource_mut::<PersistWorkers>() {
        workers.join_all();
    }
}

#[test]
fn persist_path_returns_none_for_empty_prefix() {
    let terrain = small_terrain_data(String::new());
    assert!(persist_path(&terrain, UVec2::new(2, 3)).is_none());
}

#[test]
fn persist_path_returns_none_when_parent_missing() {
    let terrain = small_terrain_data("/definitely/does/not/exist/abc-123-xyz/tile".to_string());
    // Parent path does not exist on disk — refuse to save.
    assert!(persist_path(&terrain, UVec2::new(0, 0)).is_none());
}

#[test]
fn persist_path_formats_x_y_suffix() {
    let dir = tempfile::tempdir().expect("tempdir");
    let prefix = dir.path().join("tile").to_string_lossy().into_owned();
    let terrain = small_terrain_data(prefix.clone());
    let path = persist_path(&terrain, UVec2::new(2, 3)).expect("save path");
    assert!(path.to_string_lossy().ends_with("tile-x2-y3.terrain-tile"));
}

#[test]
fn auto_save_off_skips_persist_even_with_dirty_tile() {
    let dir = tempfile::tempdir().expect("tempdir");
    let prefix = dir.path().join("tile").to_string_lossy().into_owned();
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ false);
    spawn_active_tile(
        &mut world,
        terrain_entity,
        UVec2::new(0, 0),
        small_tile(UVec2::new(0, 0), u16::MAX / 2),
        /* latched */ true,
    );

    persist_tile_edits_system(&mut world);
    // Even after a brief wait there should be no file — the
    // system bailed before spawning the write.
    let path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
    assert!(!wait_for_path(&path, 100), "auto_save = false should not touch disk",);
}

#[test]
fn unlatched_tile_is_not_persisted() {
    let dir = tempfile::tempdir().expect("tempdir");
    let prefix = dir.path().join("tile").to_string_lossy().into_owned();
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);
    spawn_active_tile(
        &mut world,
        terrain_entity,
        UVec2::new(0, 0),
        small_tile(UVec2::new(0, 0), u16::MAX / 2),
        /* latched */ false,
    );

    persist_tile_edits_system(&mut world);
    let path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
    assert!(
        !wait_for_path(&path, 100),
        "a tile without a pending save should not be saved",
    );
}

#[test]
fn latched_tile_with_auto_save_writes_to_disk() {
    for active in [true, false] {
        let dir = tempfile::tempdir().expect("tempdir");
        let prefix = dir.path().join("tile").to_string_lossy().into_owned();
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);
        let original = small_tile(UVec2::new(0, 0), u16::MAX / 2);
        spawn_active_tile(
            &mut world,
            terrain_entity,
            UVec2::new(0, 0),
            original.clone(),
            /* latched */ true,
        );

        world.set_active(terrain_entity, active);
        persist_tile_edits_system(&mut world);
        join_all_writes(&mut world);

        let path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
        assert!(
            wait_for_path(&path, 2_000),
            "expected {path:?} to be created by the background write",
        );
        let bytes = std::fs::read(&path).expect("read back");
        let decoded = decode_tile(&bytes).expect("decode round-trip");
        assert_eq!(
            decoded, original,
            "round-trip through encode_tile/decode_tile must be lossless",
        );
    }
}

/// A second stroke writes the post-edit data, not a stale snapshot.
#[test]
fn second_stroke_overwrites_first_save() {
    let dir = tempfile::tempdir().expect("tempdir");
    let prefix = dir.path().join("tile").to_string_lossy().into_owned();
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);
    let first = small_tile(UVec2::new(0, 0), u16::MAX / 4);
    let tile_entity = spawn_active_tile(
        &mut world,
        terrain_entity,
        UVec2::new(0, 0),
        first.clone(),
        /* latched */ true,
    );

    persist_tile_edits_system(&mut world);
    let path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
    assert!(wait_for_path(&path, 2_000));
    let first_bytes = std::fs::read(&path).expect("first read");

    // Mutate: a fresh stroke replaces the handle's data and
    // re-latches the tile. Simulates what
    // upload_active_tiles_system does after a second edit.
    let tile = world
        .get_component::<TerrainTile>(tile_entity)
        .map(|tile| tile.clone())
        .unwrap();
    let handle = tile.tile_data.as_ref().unwrap();
    let second = small_tile(UVec2::new(0, 0), u16::MAX);
    acacia_loader::engine::handle_reload_with(handle, second.clone());
    let mut tile = world
        .get_component::<TerrainTile>(tile_entity)
        .map(|tile| tile.clone())
        .unwrap();
    tile.pending_collider_rebuild = true;
    tile.pending_save = true;
    world.add_component(tile_entity, tile);

    persist_tile_edits_system(&mut world);
    // Give the second write enough time to land — file size /
    // contents should match `second`.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(2_000);
    loop {
        if let Ok(bytes) = std::fs::read(&path)
            && bytes != first_bytes
        {
            let decoded = decode_tile(&bytes).expect("decode");
            assert_eq!(decoded, second);
            return;
        }
        if std::time::Instant::now() >= deadline {
            panic!("second write did not land within 2 s");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Multi-tile stroke: every dirty tile lands on disk independently.
#[test]
fn multiple_latched_tiles_all_written() {
    let dir = tempfile::tempdir().expect("tempdir");
    let prefix = dir.path().join("tile").to_string_lossy().into_owned();
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);
    let tile_a = small_tile(UVec2::new(0, 0), u16::MAX / 4);
    let tile_b = small_tile(UVec2::new(1, 0), u16::MAX / 2);
    spawn_active_tile(
        &mut world,
        terrain_entity,
        UVec2::new(0, 0),
        tile_a.clone(),
        /* latched */ true,
    );
    spawn_active_tile(
        &mut world,
        terrain_entity,
        UVec2::new(1, 0),
        tile_b.clone(),
        /* latched */ true,
    );

    persist_tile_edits_system(&mut world);

    for (coord, expected) in [(UVec2::new(0, 0), &tile_a), (UVec2::new(1, 0), &tile_b)] {
        let path = PathBuf::from(format!("{prefix}-x{}-y{}.terrain-tile", coord.x, coord.y));
        assert!(wait_for_path(&path, 2_000), "expected {path:?} for tile {coord:?}",);
        let bytes = std::fs::read(&path).expect("read");
        let decoded = decode_tile(&bytes).expect("decode");
        assert_eq!(&decoded, expected);
    }
}

/// An empty `tile_path_prefix` (synthetic terrain) skips the save
/// even with `auto_save = true` — opt-in at the data level.
#[test]
fn empty_prefix_skips_persist_even_with_auto_save() {
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = spawn_terrain(&mut world, String::new(), /* auto_save */ true);
    spawn_active_tile(
        &mut world,
        terrain_entity,
        UVec2::new(0, 0),
        small_tile(UVec2::new(0, 0), u16::MAX / 2),
        /* latched */ true,
    );

    // Nothing to assert against the filesystem (there's no path),
    // but the system must not panic and must not spawn any
    // background thread doing harmful work.
    persist_tile_edits_system(&mut world);
}

// -----------------------------------------------------------------
// Bug #2 regression: write-race serialisation + atomic write
// -----------------------------------------------------------------
//
// Two consecutive ECS ticks that latch a stroke on the same tile
// each spawned `std::thread::spawn` running `fs::write`. With no
// coordination the scheduler is free to finish the *older* thread
// last — the file on disk then carries the stale bytes,
// silently reverting the author's most recent edit. The fix is
// [`PersistWorkers`]: a resource that joins the prior write
// thread for each `(entity, coord)` before spawning a new one,
// so the on-disk bytes are guaranteed to reflect the order in
// which the strokes were emitted.

/// Five rapid consecutive strokes on the same tile must leave
/// the on-disk bytes equal to the LAST stroke's encoded payload.
/// Without the per-tile join the test was flaky / could fail
/// when the older write finished after the newer one.
#[test]
fn five_consecutive_strokes_leave_last_stroke_on_disk() {
    let dir = tempfile::tempdir().expect("tempdir");
    let prefix = dir.path().join("tile").to_string_lossy().into_owned();
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);

    // Initial tile state — value gets overwritten 5 times below.
    let initial = small_tile(UVec2::new(0, 0), 0);
    let tile_entity = spawn_active_tile(
        &mut world,
        terrain_entity,
        UVec2::new(0, 0),
        initial,
        /* latched */ true,
    );

    // Five strokes, each with a distinct fill value. The LAST one
    // is what should end up on disk after all background writes
    // settle.
    let mut last_data = small_tile(UVec2::new(0, 0), 0);
    for i in 1..=5u16 {
        let stroke = small_tile(UVec2::new(0, 0), (u16::MAX / 6) * i);
        let tile = world
            .get_component::<TerrainTile>(tile_entity)
            .map(|tile| tile.clone())
            .unwrap();
        let handle = tile.tile_data.as_ref().unwrap();
        acacia_loader::engine::handle_reload_with(handle, stroke.clone());
        let mut tile = world
            .get_component::<TerrainTile>(tile_entity)
            .map(|tile| tile.clone())
            .unwrap();
        tile.pending_collider_rebuild = true;
        tile.pending_save = true;
        world.add_component(tile_entity, tile);
        persist_tile_edits_system(&mut world);
        last_data = stroke;
    }
    // Wait for every queued background write to finish before
    // asserting — without this drain, the read could race the
    // last write thread.
    join_all_writes(&mut world);

    let path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
    let bytes = std::fs::read(&path).expect("expected final file on disk");
    let decoded = decode_tile(&bytes).expect("decode last-stroke bytes");
    assert_eq!(
        decoded, last_data,
        "after 5 quick strokes the on-disk bytes must match the LAST stroke — \
             otherwise an older write thread overwrote a newer one (Bug #2)",
    );
}

/// `PersistWorkers` reaps already-finished writes on each tick so
/// the map does not grow unbounded across long editing sessions.
/// We drain explicitly to remove the timing dependency.
#[test]
fn persist_workers_drain_finished_handles() {
    let dir = tempfile::tempdir().expect("tempdir");
    let prefix = dir.path().join("tile").to_string_lossy().into_owned();
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);
    spawn_active_tile(
        &mut world,
        terrain_entity,
        UVec2::new(0, 0),
        small_tile(UVec2::new(0, 0), u16::MAX / 2),
        /* latched */ true,
    );

    persist_tile_edits_system(&mut world);
    join_all_writes(&mut world);

    // After the explicit drain the in-flight count is zero —
    // every spawned write was awaited.
    let workers = world.get_resource::<PersistWorkers>().expect("workers");
    assert_eq!(workers.in_flight_count(), 0);
}

/// Atomic-write smoke test: a single write lands the EXACT
/// encoded bytes (no truncation, no leftover `.tmp` file). The
/// rename + cleanup logic is exercised end-to-end via the public
/// system path.
#[test]
fn atomic_write_leaves_no_leftover_tmp_and_full_payload() {
    let dir = tempfile::tempdir().expect("tempdir");
    let prefix = dir.path().join("tile").to_string_lossy().into_owned();
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);
    let original = small_tile(UVec2::new(0, 0), u16::MAX / 3);
    spawn_active_tile(
        &mut world,
        terrain_entity,
        UVec2::new(0, 0),
        original.clone(),
        /* latched */ true,
    );

    persist_tile_edits_system(&mut world);
    join_all_writes(&mut world);

    let final_path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
    let tmp_path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile.tmp"));

    // The final path must exist and decode losslessly.
    let bytes = std::fs::read(&final_path).expect("final file");
    let decoded = decode_tile(&bytes).expect("decode");
    assert_eq!(decoded, original);

    // The `.tmp` sibling must NOT exist — `atomic_write` either
    // succeeded (rename consumed the tmp) or failed and cleaned
    // up the tmp explicitly.
    assert!(
        !tmp_path.exists(),
        "leftover .tmp file present at {tmp_path:?} after successful write",
    );
}

/// The plugin runs the collider sync in the same phase as the persistence
/// system. A latched tile must still reach the disk while both systems run.
#[cfg(feature = "physics-3d")]
#[test]
fn plugin_saves_a_latched_tile_while_the_collider_sync_runs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let prefix = dir.path().join("tile").to_string_lossy().into_owned();
    let mut app = acacia_app::App::new();
    app.add_plugin(crate::TerrainPlugin3D);
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");
    app.world.register_component::<acacia_ecs::Transform3D>("Transform3D");
    let terrain_entity = spawn_terrain(&mut app.world, prefix.clone(), /* auto_save */ true);
    let original = small_tile(UVec2::new(0, 0), u16::MAX / 2);
    spawn_active_tile(
        &mut app.world,
        terrain_entity,
        UVec2::new(0, 0),
        original.clone(),
        /* latched */ true,
    );

    app.run_once();
    join_all_writes(&mut app.world);

    let path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
    assert!(path.exists(), "the stroke-end latch must reach the persistence system",);
    let decoded = decode_tile(&std::fs::read(&path).expect("read back")).expect("decode");
    assert_eq!(decoded, original);
}

/// Bytes no tile encodes to, written over a saved tile to see whether a
/// later tick saves it again.
const SENTINEL: &[u8] = b"not a terrain tile";

/// The collider sync visits active tiles only, so an inactive tile keeps
/// its collider latch; the save is still made once, not again every tick.
#[test]
fn an_inactive_latched_tile_is_saved_once() {
    let dir = tempfile::tempdir().expect("tempdir");
    let prefix = dir.path().join("tile").to_string_lossy().into_owned();
    let mut app = acacia_app::App::new();
    app.add_plugin(crate::TerrainPlugin3D);
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");
    app.world.register_component::<acacia_ecs::Transform3D>("Transform3D");
    let terrain_entity = spawn_terrain(&mut app.world, prefix.clone(), /* auto_save */ true);
    let tile_entity = spawn_active_tile(
        &mut app.world,
        terrain_entity,
        UVec2::new(0, 0),
        small_tile(UVec2::new(0, 0), u16::MAX / 2),
        /* latched */ true,
    );
    app.world.set_active(tile_entity, false);

    app.run_once();
    join_all_writes(&mut app.world);
    let path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
    assert!(path.exists(), "the stroke must be saved");

    std::fs::write(&path, SENTINEL).expect("overwrite the saved tile");
    app.run_once();
    join_all_writes(&mut app.world);
    assert_eq!(
        std::fs::read(&path).expect("read back"),
        SENTINEL,
        "a tile saved for its stroke must not be saved again on the next tick",
    );
}

/// The save consumes its own latch and leaves the collider latch to the
/// collider sync.
#[test]
fn a_saved_tile_is_not_written_again_until_the_next_stroke() {
    let dir = tempfile::tempdir().expect("tempdir");
    let prefix = dir.path().join("tile").to_string_lossy().into_owned();
    let mut world = World::new();
    register(&mut world);
    let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);
    let tile_entity = spawn_active_tile(
        &mut world,
        terrain_entity,
        UVec2::new(0, 0),
        small_tile(UVec2::new(0, 0), u16::MAX / 2),
        /* latched */ true,
    );

    persist_tile_edits_system(&mut world);
    join_all_writes(&mut world);
    let path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
    assert!(path.exists(), "the stroke must be saved");

    std::fs::write(&path, SENTINEL).expect("overwrite the saved tile");
    persist_tile_edits_system(&mut world);
    join_all_writes(&mut world);
    assert_eq!(
        std::fs::read(&path).expect("read back"),
        SENTINEL,
        "a saved tile must wait for its next stroke",
    );

    let tile = world
        .get_component::<TerrainTile>(tile_entity)
        .map(|tile| tile.clone())
        .expect("tile");
    assert!(!tile.pending_save, "the save consumes its latch");
    assert!(
        tile.pending_collider_rebuild,
        "the collider latch is the collider sync's to consume",
    );
}

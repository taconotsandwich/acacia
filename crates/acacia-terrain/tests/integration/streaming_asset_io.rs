//! End-to-end streaming → asset I/O integration test.
//!
//! Drives the streaming system against a real
//! [`acacia_loader::AssetServer`] backed by a
//! [`acacia_loader::DevelopmentCatalog`] and
//! [`acacia_loader::DevelopmentProvider`] pointing at a tempdir of
//! encoded `.terrain-tile` blobs. Verifies that:
//!
//! 1. The streaming system resolves each tile's asset id from the
//!    parent terrain's tile map.
//! 2. The asset server actually delivers tile bytes off disk (the
//!    runtime tokio runtime drives the async load completion).
//! 3. The state machine walks `Unloaded → Loading → Loaded →
//!    Active` once the handle reports `AssetState::Loaded`.
//!
//! Closes the gap where the existing
//! `streaming_collider_integration.rs` mocks the loader by calling
//! `handle.set_loaded` directly. This file is the first place we
//! exercise the production wiring end-to-end.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use acacia_core::AssetState;
use acacia_core::{AssetId, Entity, HeightmapFormat};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::world::World;
use acacia_loader::{AssetServer, DevelopmentCatalog, DevelopmentProvider, Handle};
use acacia_terrain::tile_loader::{derived::rebuild_derived_tile_data, payload::encode_tile};
use acacia_terrain::{
    HoleMask, StreamingConfig, Terrain3D, TerrainData, TerrainTile, TerrainTileDataLoader, TileState,
    terrain_streaming_system,
};
use glam::{UVec2, Vec3};

/// Per-test unique tempdir. Tests must clean up on success.
fn tempdir(stem: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("acacia_terrain_stream_{stem}_{nanos}"));
    fs::create_dir_all(&dir).expect("create tempdir");
    dir
}

/// Encode a minimal flat tile to bytes, with `coord` baked into the
/// container header so the round-tripped struct preserves identity.
fn encode_flat_tile_bytes(coord: UVec2, resolution: u32) -> Vec<u8> {
    let pixels = (resolution * resolution) as usize;
    let mut tile = acacia_terrain::engine::terrain3d::new_terrain_tile_data(
        acacia_terrain::engine::terrain3d::TerrainTileDataFields {
            coord,
            heightmap: vec![0u8; pixels * 2],
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: vec![0u8; pixels],
            normal_map: Vec::new(),
        },
    );
    rebuild_derived_tile_data(&mut tile, HeightmapFormat::R16Unorm, (0.0, 1.0), 1.0).expect("derive flat tile data");
    encode_tile(&tile, HeightmapFormat::R16Unorm).expect("encode flat tile")
}

fn register_components(world: &mut World) {
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<Children>("Children");
    world.register_component::<Parent>("Parent");
}

fn wait_for_loaded<T: acacia_core::Asset>(handle: &Handle<T>, server: &AssetServer) {
    let start = Instant::now();
    loop {
        // The server's async runtime parks completed loads in
        // `pending_completions` / the event channel; drain them so
        // every tick advances dependent assets too. The terrain
        // tile blobs have no dependencies, but draining keeps the
        // event queue from growing unboundedly during the wait.
        server.process_dependencies();
        let _ = server.drain_events();
        match handle.state() {
            AssetState::Loaded => return,
            AssetState::Failed => panic!(
                "asset entered Failed state: {:?}",
                acacia_loader::engine::handle_error(handle).map(|e| e.to_string())
            ),
            _ => {}
        }
        if start.elapsed() > Duration::from_secs(5) {
            panic!("timed out waiting for tile asset (state: {:?})", handle.state());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for_failed<T: acacia_core::Asset>(handle: &Handle<T>, server: &AssetServer) {
    let start = Instant::now();
    loop {
        server.process_dependencies();
        let _ = server.drain_events();
        match handle.state() {
            AssetState::Failed => return,
            AssetState::Loaded => panic!("expected Failed state, got Loaded"),
            _ => {}
        }
        if start.elapsed() > Duration::from_secs(5) {
            panic!("timed out waiting for tile failure (state: {:?})", handle.state());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn streaming_loads_tile_blob_via_asset_server_load_by_id() {
    let dir = tempdir("via_load_id");

    let resolution = 17;
    let coords = [UVec2::new(0, 0), UVec2::new(1, 0)];
    let mut tile_ids = Vec::new();
    for coord in coords {
        let bytes = encode_flat_tile_bytes(coord, resolution);
        let filename = format!("world-x{}-y{}.terrain-tile", coord.x, coord.y);
        fs::write(dir.join(&filename), &bytes).expect("write tile");
        tile_ids.push((coord, filename, AssetId::new()));
    }

    let mut catalog = DevelopmentCatalog::new();
    for (_, filename, id) in &tile_ids {
        catalog.register(*id, "acacia.terrain.tiledata", filename, Some(filename));
    }

    let provider = DevelopmentProvider::new(&dir);
    let mut server = AssetServer::new();
    server.register_loader(TerrainTileDataLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);

    let tiles = tile_ids
        .iter()
        .map(|(coord, _, id)| (coord.to_array(), *id))
        .collect::<BTreeMap<_, _>>();
    let terrain_data =
        acacia_terrain::engine::terrain3d::new_terrain_data(acacia_terrain::engine::terrain3d::TerrainDataFields {
            grid_size: UVec2::new(2, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 10.0),
            heightmap_resolution: resolution,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: resolution,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_filter: acacia_ecs::CollisionFilter {
                membership: u32::MAX,
                mask: u32::MAX,
            },
            tiles,
        });
    let terrain_data_handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&terrain_data_handle);
    acacia_loader::engine::handle_set_loaded(&terrain_data_handle, terrain_data);

    let mut world = World::new();
    register_components(&mut world);
    world.insert_resource(server);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain3D::default()
            .with_terrain_data(terrain_data_handle)
            .with_world_origin_xz(glam::Vec2::ZERO)
            .with_streaming_config({
                let mut streaming = StreamingConfig::default();
                streaming.load_distance = 10_000.0;
                streaming.hysteresis_margin = 100.0;
                streaming.memory_budget_mb = 0;
                streaming.max_concurrent_loads = u32::MAX;
                streaming.mip_streaming = true;
                streaming
            })
            .with_clipmap_levels(6)
            .with_clipmap_base_resolution(64)
            .with_collision_resolution(0),
    );

    // Tick 1: spawn tile children, transition every Unloaded to
    // Loading via `AssetServer::load_key`. Camera at the centre so
    // both tiles are in range.
    let camera = Vec3::new(64.0, 0.0, 32.0);
    terrain_streaming_system(&mut world, camera);
    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .expect("streaming spawned children");
    assert_eq!(children.len(), 2);
    for child in &children {
        let tile = world.get_component::<TerrainTile>(*child).unwrap();
        assert_eq!(tile.state, TileState::Loading);
        let handle = tile.tile_data.as_ref().expect("Loading tile must carry a handle");
        // The handle id must match the catalog entry — proves the
        // streaming system went through `load_key`, not the
        // unmanaged programmatic path (which produces a fresh
        // `AssetId::new()` per tile).
        let expected_id = tile_ids
            .iter()
            .find(|(c, _, _)| *c == tile.coord)
            .map(|(_, _, id)| *id)
            .unwrap();
        assert_eq!(
            handle.id(),
            expected_id,
            "streaming should pass through AssetServer.load_key for tile {:?}",
            tile.coord,
        );
    }

    // Wait until every tile's handle reaches Loaded. The asset
    // server runs the actual disk read on its tokio runtime.
    {
        let server = world.resource::<AssetServer>();
        for child in &children {
            let tile = world.get_component::<TerrainTile>(*child).unwrap();
            wait_for_loaded(tile.tile_data.as_ref().unwrap(), &server);
        }
    }

    // Tick 2: every handle is Loaded → promote Loading to Loaded.
    terrain_streaming_system(&mut world, camera);
    for child in &children {
        let tile = world.get_component::<TerrainTile>(*child).unwrap();
        assert_eq!(tile.state, TileState::Loaded);
    }

    // Tick 3: Loaded → Active.
    terrain_streaming_system(&mut world, camera);
    for child in &children {
        let tile = world.get_component::<TerrainTile>(*child).unwrap();
        assert_eq!(tile.state, TileState::Active);
    }

    let _ = fs::remove_dir_all(&dir);
}

/// When the catalog has no entry for the requested tile key, the
/// streaming system must (a) not panic, (b) leave the tile in a
/// recoverable state, and (c) log the failure. The returned handle
/// records the catalog error as `Failed`, so the next streaming tick
/// returns the tile to `Unloaded`.
#[test]
fn streaming_handles_missing_tile_blob_gracefully() {
    let mut server = AssetServer::new();
    server.register_loader(TerrainTileDataLoader);
    // Catalog is intentionally empty — `load_key` will return a
    // `NotFound` AssetError that the streaming system logs.
    server.add_catalog(DevelopmentCatalog::new());
    server.add_provider(DevelopmentProvider::new(std::env::temp_dir()));

    let terrain_data =
        acacia_terrain::engine::terrain3d::new_terrain_data(acacia_terrain::engine::terrain3d::TerrainDataFields {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 10.0),
            heightmap_resolution: 17,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: 17,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_filter: acacia_ecs::CollisionFilter {
                membership: u32::MAX,
                mask: u32::MAX,
            },
            tiles: BTreeMap::from([([0, 0], AssetId::new())]),
        });
    let handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, terrain_data);

    let mut world = World::new();
    register_components(&mut world);
    world.insert_resource(server);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain3D::default()
            .with_terrain_data(handle)
            .with_world_origin_xz(glam::Vec2::ZERO)
            .with_streaming_config({
                let mut streaming = StreamingConfig::default();
                streaming.load_distance = 10_000.0;
                streaming.hysteresis_margin = 100.0;
                streaming.memory_budget_mb = 0;
                streaming.max_concurrent_loads = u32::MAX;
                streaming.mip_streaming = true;
                streaming
            })
            .with_clipmap_levels(6)
            .with_clipmap_base_resolution(64)
            .with_collision_resolution(0),
    );

    // First tick must complete without panicking. The tile entity is
    // created and pushed to Loading with a handle that fails against
    // the empty catalog.
    terrain_streaming_system(&mut world, Vec3::ZERO);
    let child = world.get_component::<Children>(terrain_entity).map(|c| c.0[0]).unwrap();
    let tile_handle = {
        let tile = world.get_component::<TerrainTile>(child).unwrap();
        assert_eq!(tile.state, TileState::Loading);
        tile.tile_data.clone().unwrap()
    };
    {
        let server = world.resource::<AssetServer>();
        wait_for_failed(&tile_handle, &server);
    }
    assert_eq!(tile_handle.state(), AssetState::Failed);

    terrain_streaming_system(&mut world, Vec3::ZERO);
    let tile = world.get_component::<TerrainTile>(child).unwrap();
    assert_eq!(tile.state, TileState::Unloaded);
    assert!(tile.tile_data.is_none());
}

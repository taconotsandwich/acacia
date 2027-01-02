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

use acacia_terrain::engine::terrain3d::TerrainDataHandle;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use acacia_core::{AssetId, AssetState, Entity, HeightmapFormat, Vector2};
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
            .with_terrain_data_handle(terrain_data_handle)
            .with_world_origin_xz(Vector2::ZERO)
            .with_streaming_config(StreamingConfig {
                load_distance: 10_000.0,
                hysteresis_margin: 100.0,
                memory_budget_mb: 0,
                max_concurrent_loads: u32::MAX,
                mip_streaming: true,
            })
            .with_clipmap_levels(6)
            .with_clipmap_base_resolution(64)
            .with_collision_resolution(0),
    );

    // Tick 1: spawn tile children, transition every Unloaded to
    // Loading via `AssetServer::load`. Camera at the centre so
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
        // streaming system went through `AssetServer::load`, not the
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
            "streaming should pass through AssetServer::load for tile {:?}",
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

/// When the catalog has no entry for the requested tile asset id, the
/// streaming system must (a) not panic, (b) leave the tile latched in
/// `Loading` without retrying every frame, and (c) log the failure.
#[test]
fn streaming_handles_missing_tile_blob_gracefully() {
    let mut server = AssetServer::new();
    server.register_loader(TerrainTileDataLoader);
    // Catalog is intentionally empty — `AssetServer::load` will return a
    // `NotFound` AssetError that the streaming system logs once.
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
            .with_terrain_data_handle(handle)
            .with_world_origin_xz(Vector2::ZERO)
            .with_streaming_config(StreamingConfig {
                load_distance: 10_000.0,
                hysteresis_margin: 100.0,
                memory_budget_mb: 0,
                max_concurrent_loads: u32::MAX,
                mip_streaming: true,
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
    assert_eq!(
        tile.state,
        TileState::Loading,
        "broken tile must stay latched in Loading while in range"
    );
    assert!(tile.tile_data.is_some());
    drop(tile);

    // Walking past unload_distance cleanly unloads the failed tile.
    terrain_streaming_system(&mut world, Vec3::new(50_000.0, 0.0, 0.0));
    let tile = world.get_component::<TerrainTile>(child).unwrap();
    assert_eq!(tile.state, TileState::Unloaded);
    assert!(tile.tile_data.is_none());
}

fn encode_constant_height_tile(coord: UVec2, resolution: u32, height: f32) -> Vec<u8> {
    let pixels = (resolution * resolution) as usize;
    let mut heightmap = Vec::with_capacity(pixels * 4);
    for _ in 0..pixels {
        heightmap.extend_from_slice(&height.to_le_bytes());
    }
    let mut tile = acacia_terrain::engine::terrain3d::new_terrain_tile_data(
        acacia_terrain::engine::terrain3d::TerrainTileDataFields {
            coord,
            heightmap,
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: vec![0u8; pixels],
            normal_map: Vec::new(),
        },
    );
    rebuild_derived_tile_data(&mut tile, HeightmapFormat::R32Float, (-100.0, 100.0), 64.0).expect("derive tile");
    encode_tile(&tile, HeightmapFormat::R32Float).expect("encode tile")
}

fn publish_tile_to_store(
    project: &std::path::Path,
    target: &acacia_asset::ImportTarget,
    rel_path: &str,
    bytes: &[u8],
) -> AssetId {
    use acacia_asset::{
        AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImporterActionIdentity,
        ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore, hash_bytes,
    };
    let mut write = ProjectImportStore::begin_write(project).expect("begin store write");
    let savepoint = write.begin_savepoint().expect("begin savepoint");
    let id = write
        .registry_mut()
        .register_authored_source(rel_path, "acacia.terrain.tiledata")
        .expect("register tile source");
    let staged = savepoint.output_dir().join("tile.bin");
    fs::write(&staged, bytes).expect("write staged tile");
    let prepared = savepoint.prepare(&[staged]).expect("prepare savepoint");
    let digest = prepared.outputs().next().unwrap().object_sha256().clone();
    write
        .manifest_mut(target)
        .upsert(ImportRecord {
            action: ImportActionIdentity::new(
                ImportPrimaryInput::new(id, AssetKey::project(rel_path).unwrap(), hash_bytes(bytes)).unwrap(),
                Vec::new(),
                Vec::new(),
                ImporterSettings::empty(),
                target.clone(),
                ImporterActionIdentity::new(
                    "terrain-tile",
                    "0",
                    "tile",
                    "acacia-terrain3d",
                    "test-engine",
                    ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![ManifestOutput {
                asset_id: id,
                subasset: None,
                type_name: "acacia.terrain.tiledata".to_string(),
                object_sha256: digest,
                dependencies: Vec::new(),
                references: Vec::new(),
            }],
        })
        .expect("upsert manifest");
    write.publish_savepoint(prepared).expect("publish savepoint");
    write.commit().expect("commit store");
    id
}

fn make_test_terrain_data(
    grid_size: UVec2,
    height_range: (f32, f32),
    resolution: u32,
    heightmap_format: HeightmapFormat,
    tiles: BTreeMap<[u32; 2], AssetId>,
) -> TerrainData {
    acacia_terrain::engine::terrain3d::new_terrain_data(acacia_terrain::engine::terrain3d::TerrainDataFields {
        grid_size,
        tile_world_size: 64.0,
        height_range,
        heightmap_resolution: resolution,
        heightmap_format,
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
    })
}

#[test]
fn absent_cell_stays_unloaded_without_issuing_load_when_server_present() {
    let dir = tempdir("absent_cell");
    let tile_00_id = AssetId::new();
    let bytes = encode_flat_tile_bytes(UVec2::new(0, 0), 17);
    fs::write(dir.join("t00.terrain-tile"), &bytes).unwrap();
    let mut catalog = DevelopmentCatalog::new();
    catalog.register(
        tile_00_id,
        "acacia.terrain.tiledata",
        "t00.terrain-tile",
        Some("t00.terrain-tile"),
    );

    let mut server = AssetServer::new();
    server.register_loader(TerrainTileDataLoader);
    server.add_catalog(catalog);
    server.add_provider(DevelopmentProvider::new(&dir));

    let terrain_data = make_test_terrain_data(
        UVec2::new(2, 1),
        (0.0, 10.0),
        17,
        HeightmapFormat::R16Unorm,
        BTreeMap::from([([0, 0], tile_00_id)]),
    );
    let data_handle = Handle::from_loaded(AssetId::new(), std::sync::Arc::new(terrain_data));

    let mut world = World::new();
    register_components(&mut world);
    world.insert_resource(server);
    let terrain = world.spawn();
    world.add_component(
        terrain,
        Terrain3D::default()
            .with_terrain_data_handle(data_handle)
            .with_streaming_config(StreamingConfig {
                load_distance: 10_000.0,
                hysteresis_margin: 100.0,
                memory_budget_mb: 0,
                max_concurrent_loads: 4,
                mip_streaming: true,
            }),
    );

    terrain_streaming_system(&mut world, Vec3::new(64.0, 0.0, 32.0));
    let children: Vec<Entity> = world
        .get_component::<Children>(terrain)
        .map(|c| c.0.iter().copied().collect())
        .unwrap();
    let tile_00 = children
        .iter()
        .map(|c| world.get_component::<TerrainTile>(*c).unwrap())
        .find(|t| t.coord == UVec2::new(0, 0))
        .unwrap();
    let tile_10 = children
        .iter()
        .map(|c| world.get_component::<TerrainTile>(*c).unwrap())
        .find(|t| t.coord == UVec2::new(1, 0))
        .unwrap();
    assert_eq!(tile_00.state, TileState::Loading);
    assert_eq!(tile_10.state, TileState::Unloaded, "absent cell must stay Unloaded");
    assert!(
        tile_10.tile_data.is_none(),
        "absent cell must issue no AssetServer::load"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn failed_tile_stays_latched_and_recovers_on_reimport_without_moving() {
    use acacia_asset::{ImportTarget, ProjectImportStore};
    use acacia_loader::development::mount_project_imports;

    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    // Publish broken tile at (0, 0) and healthy tile at (1, 0).
    let broken_id = publish_tile_to_store(
        project.path(),
        &target,
        "assets/t00.terrain-tile",
        b"corrupt-tile-bytes",
    );
    let healthy_bytes = encode_constant_height_tile(UVec2::new(1, 0), 5, 15.0);
    let healthy_id = publish_tile_to_store(project.path(), &target, "assets/t10.terrain-tile", &healthy_bytes);

    let mut server = AssetServer::new();
    server.register_loader(TerrainTileDataLoader);
    mount_project_imports(
        &mut server,
        std::sync::Arc::new(ProjectImportStore::open(project.path()).unwrap()),
        target.clone(),
    )
    .unwrap();

    let terrain_data = make_test_terrain_data(
        UVec2::new(2, 1),
        (-100.0, 100.0),
        5,
        HeightmapFormat::R32Float,
        BTreeMap::from([([0, 0], broken_id), ([1, 0], healthy_id)]),
    );
    let data_handle = Handle::from_loaded(AssetId::new(), std::sync::Arc::new(terrain_data));

    let mut world = World::new();
    register_components(&mut world);
    world.insert_resource(server);
    let terrain = world.spawn();
    world.add_component(
        terrain,
        Terrain3D::default()
            .with_terrain_data_handle(data_handle)
            .with_streaming_config(StreamingConfig {
                load_distance: 10_000.0,
                hysteresis_margin: 100.0,
                memory_budget_mb: 0,
                // Cap = 1 proves a latched failed tile does NOT starve healthy tiles.
                max_concurrent_loads: 1,
                mip_streaming: false,
            }),
    );

    // Camera stays parked at (32, 0, 32) the entire test — never moves!
    let camera = Vec3::new(32.0, 0.0, 32.0);
    terrain_streaming_system(&mut world, camera);
    let child_00 = world
        .get_component::<Children>(terrain)
        .unwrap()
        .0
        .iter()
        .copied()
        .find(|c| world.get_component::<TerrainTile>(*c).unwrap().coord == UVec2::new(0, 0))
        .unwrap();
    let child_10 = world
        .get_component::<Children>(terrain)
        .unwrap()
        .0
        .iter()
        .copied()
        .find(|c| world.get_component::<TerrainTile>(*c).unwrap().coord == UVec2::new(1, 0))
        .unwrap();

    let broken_handle = world
        .get_component::<TerrainTile>(child_00)
        .unwrap()
        .tile_data
        .clone()
        .unwrap();
    {
        let server = world.resource::<AssetServer>();
        wait_for_failed(&broken_handle, &server);
    }

    // Subsequent ticks with the file still broken must keep (0, 0) latched in Loading
    // (no Unloaded thrash) AND allow healthy (1, 0) to load despite max_concurrent_loads = 1.
    terrain_streaming_system(&mut world, camera);
    assert_eq!(
        world.get_component::<TerrainTile>(child_00).unwrap().state,
        TileState::Loading,
        "broken tile must stay latched in Loading without thrashing back to Unloaded"
    );
    assert_eq!(
        world.get_component::<TerrainTile>(child_10).unwrap().state,
        TileState::Loading,
        "latched failed tile must not consume max_concurrent_loads slot"
    );
    let healthy_handle = world
        .get_component::<TerrainTile>(child_10)
        .unwrap()
        .tile_data
        .clone()
        .unwrap();
    {
        let server = world.resource::<AssetServer>();
        wait_for_loaded(&healthy_handle, &server);
    }

    // Repair the broken tile on disk and reimport WITHOUT moving the camera.
    let repaired_bytes = encode_constant_height_tile(UVec2::new(0, 0), 5, 27.5);
    let repaired_id = publish_tile_to_store(project.path(), &target, "assets/t00.terrain-tile", &repaired_bytes);
    assert_eq!(repaired_id, broken_id);
    {
        let mut server = world.resource_mut::<AssetServer>();
        mount_project_imports(
            &mut server,
            std::sync::Arc::new(ProjectImportStore::open(project.path()).unwrap()),
            target.clone(),
        )
        .unwrap();
    }
    {
        let server = world.resource::<AssetServer>();
        wait_for_loaded(&broken_handle, &server);
    }

    // Two ticks promote Loading -> Loaded -> Active without moving the camera.
    terrain_streaming_system(&mut world, camera);
    terrain_streaming_system(&mut world, camera);
    let tile_00 = world.get_component::<TerrainTile>(child_00).unwrap();
    assert_eq!(
        tile_00.state,
        TileState::Active,
        "repaired tile must become Active without moving"
    );
    let surface_height =
        acacia_terrain::TerrainSurface::new(&world.get_component::<Terrain3D>(terrain).unwrap(), [tile_00])
            .and_then(|s| s.height(camera));
    assert_eq!(surface_height, Some(27.5));
}

#[test]
fn scripted_tile_survives_terrain_data_reload_and_logs_one_warning_on_conflict() {
    use std::sync::{Arc, Mutex};

    struct CaptureWarnings(Arc<Mutex<Vec<String>>>);
    impl tracing::Subscriber for CaptureWarnings {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() <= tracing::Level::WARN
        }
        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            if *event.metadata().level() == tracing::Level::WARN {
                struct Visitor(String);
                impl tracing::field::Visit for Visitor {
                    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                        if field.name() == "message" {
                            self.0 = format!("{value:?}");
                        }
                    }
                }
                let mut v = Visitor(String::new());
                event.record(&mut v);
                self.0.lock().unwrap().push(v.0);
            }
        }
        fn enter(&self, _span: &tracing::span::Id) {}
        fn exit(&self, _span: &tracing::span::Id) {}
    }

    let dir = tempdir("scripted_conflict");
    let authored_tile_id = AssetId::new();
    let authored_bytes = encode_constant_height_tile(UVec2::ZERO, 5, 9.0);
    fs::write(dir.join("t00.terrain-tile"), &authored_bytes).unwrap();
    let mut catalog = DevelopmentCatalog::new();
    catalog.register(
        authored_tile_id,
        "acacia.terrain.tiledata",
        "t00.terrain-tile",
        Some("t00.terrain-tile"),
    );
    let mut server = AssetServer::new();
    server.register_loader(TerrainTileDataLoader);
    server.add_catalog(catalog);
    server.add_provider(DevelopmentProvider::new(&dir));

    let data_v1 = make_test_terrain_data(
        UVec2::new(1, 1),
        (-100.0, 100.0),
        5,
        HeightmapFormat::R32Float,
        BTreeMap::new(),
    );
    let data_handle = Handle::from_loaded(AssetId::new(), Arc::new(data_v1));

    let mut world = World::new();
    register_components(&mut world);
    world.insert_resource(server);
    let terrain = world.spawn();
    world.add_component(
        terrain,
        Terrain3D::default()
            .with_terrain_data_handle(data_handle.clone())
            .with_streaming_config(StreamingConfig {
                load_distance: 100.0,
                hysteresis_margin: 10.0,
                memory_budget_mb: 1,
                max_concurrent_loads: 4,
                mip_streaming: false,
            }),
    );

    // Tick 1 spawns empty cell (0, 0).
    terrain_streaming_system(&mut world, Vec3::new(32.0, 0.0, 32.0));
    let child = world.get_component::<Children>(terrain).unwrap().0[0];
    let checked = {
        let terrain_comp = world.get_component::<Terrain3D>(terrain).unwrap();
        let heights = vec![55.0f32; 25];
        acacia_terrain::engine::terrain3d::check_tile_content(
            &terrain_comp,
            UVec2::ZERO,
            &acacia_terrain::TerrainTileContent {
                heights: &heights,
                ..Default::default()
            },
        )
        .unwrap()
    };
    {
        let mut tile = world.get_component_mut::<TerrainTile>(child).unwrap();
        acacia_terrain::engine::terrain3d::fill_script_tile(&mut tile, checked).unwrap();
    }

    // Even when camera moves far away, scripted tile is NEVER evicted.
    terrain_streaming_system(&mut world, Vec3::new(99_999.0, 0.0, 99_999.0));
    assert_eq!(
        world.get_component::<TerrainTile>(child).unwrap().state,
        TileState::Active
    );
    assert!(world.get_component::<TerrainTile>(child).unwrap().scripted);

    // Reload TerrainData so it now lists authored_tile_id at (0, 0).
    let data_v2 = make_test_terrain_data(
        UVec2::new(1, 1),
        (-100.0, 100.0),
        5,
        HeightmapFormat::R32Float,
        BTreeMap::from([([0, 0], authored_tile_id)]),
    );
    assert!(acacia_loader::engine::handle_reload_with(&data_handle, data_v2));

    let warnings = Arc::new(Mutex::new(Vec::new()));
    acacia_tracing_test_support::with_subscriber(CaptureWarnings(warnings.clone()), || {
        for _ in 0..3 {
            terrain_streaming_system(&mut world, Vec3::new(32.0, 0.0, 32.0));
        }
    });

    // Script's tile must stay Active with height 55.0, and EXACTLY ONE warning logged across 3 ticks.
    let tile = world.get_component::<TerrainTile>(child).unwrap();
    assert_eq!(tile.state, TileState::Active);
    assert!(tile.scripted);
    let height = acacia_terrain::TerrainSurface::new(&world.get_component::<Terrain3D>(terrain).unwrap(), [tile])
        .and_then(|s| s.height(Vec3::new(32.0, 0.0, 32.0)));
    assert_eq!(height, Some(55.0));
    let recorded = warnings.lock().unwrap();
    assert_eq!(
        recorded.len(),
        1,
        "expected exactly ONE conflict warning across 3 ticks, got: {recorded:?}"
    );
    drop(recorded);

    // Once the script releases its tile, streaming loads the authored tile.
    {
        let mut tile = world.get_component_mut::<TerrainTile>(child).unwrap();
        acacia_terrain::engine::terrain3d::release_script_tile(&mut tile).unwrap();
    }
    terrain_streaming_system(&mut world, Vec3::new(32.0, 0.0, 32.0));
    let authored_handle = world
        .get_component::<TerrainTile>(child)
        .unwrap()
        .tile_data
        .clone()
        .unwrap();
    assert_eq!(authored_handle.id(), authored_tile_id);
    {
        let server = world.resource::<AssetServer>();
        wait_for_loaded(&authored_handle, &server);
    }
    terrain_streaming_system(&mut world, Vec3::new(32.0, 0.0, 32.0));
    terrain_streaming_system(&mut world, Vec3::new(32.0, 0.0, 32.0));
    let tile = world.get_component::<TerrainTile>(child).unwrap();
    assert_eq!(tile.state, TileState::Active);
    let height = acacia_terrain::TerrainSurface::new(&world.get_component::<Terrain3D>(terrain).unwrap(), [tile])
        .and_then(|s| s.height(Vec3::new(32.0, 0.0, 32.0)));
    assert_eq!(height, Some(9.0));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reloading_terrain_data_evicts_removed_or_replaced_streamed_tiles() {
    let dir = tempdir("reload_terrain_data");
    let tile_a_id = AssetId::new();
    let tile_b_id = AssetId::new();
    fs::write(
        dir.join("a.terrain-tile"),
        encode_constant_height_tile(UVec2::ZERO, 5, 11.0),
    )
    .unwrap();
    fs::write(
        dir.join("b.terrain-tile"),
        encode_constant_height_tile(UVec2::ZERO, 5, 22.0),
    )
    .unwrap();
    let mut catalog = DevelopmentCatalog::new();
    catalog.register(
        tile_a_id,
        "acacia.terrain.tiledata",
        "a.terrain-tile",
        Some("a.terrain-tile"),
    );
    catalog.register(
        tile_b_id,
        "acacia.terrain.tiledata",
        "b.terrain-tile",
        Some("b.terrain-tile"),
    );
    let mut server = AssetServer::new();
    server.register_loader(TerrainTileDataLoader);
    server.add_catalog(catalog);
    server.add_provider(DevelopmentProvider::new(&dir));

    let make_data = |tiles: BTreeMap<[u32; 2], AssetId>| {
        make_test_terrain_data(UVec2::new(1, 1), (-100.0, 100.0), 5, HeightmapFormat::R32Float, tiles)
    };
    let data_handle = Handle::from_loaded(
        AssetId::new(),
        std::sync::Arc::new(make_data(BTreeMap::from([([0, 0], tile_a_id)]))),
    );

    let mut world = World::new();
    register_components(&mut world);
    world.insert_resource(server);
    world.insert_resource(acacia_terrain::TerrainGpuReleaseQueue::default());
    let terrain = world.spawn();
    world.add_component(
        terrain,
        Terrain3D::default().with_terrain_data_handle(data_handle.clone()),
    );

    let camera = Vec3::new(32.0, 0.0, 32.0);
    terrain_streaming_system(&mut world, camera);
    let child = world.get_component::<Children>(terrain).unwrap().0[0];
    let handle_a = world
        .get_component::<TerrainTile>(child)
        .unwrap()
        .tile_data
        .clone()
        .unwrap();
    {
        let server = world.resource::<AssetServer>();
        wait_for_loaded(&handle_a, &server);
    }
    terrain_streaming_system(&mut world, camera);
    terrain_streaming_system(&mut world, camera);
    assert_eq!(
        world.get_component::<TerrainTile>(child).unwrap().state,
        TileState::Active
    );

    // Swap tile (0, 0) from tile_a_id to tile_b_id via TerrainData reload.
    assert!(acacia_loader::engine::handle_reload_with(
        &data_handle,
        make_data(BTreeMap::from([([0, 0], tile_b_id)]))
    ));
    terrain_streaming_system(&mut world, camera);
    let released = world.resource_mut::<acacia_terrain::TerrainGpuReleaseQueue>().drain();
    assert_eq!(released, vec![(terrain, UVec2::ZERO)]);
    let handle_b = world
        .get_component::<TerrainTile>(child)
        .unwrap()
        .tile_data
        .clone()
        .unwrap();
    assert_eq!(
        handle_b.id(),
        tile_b_id,
        "streaming must switch to replaced tile AssetId"
    );
    {
        let server = world.resource::<AssetServer>();
        wait_for_loaded(&handle_b, &server);
    }
    terrain_streaming_system(&mut world, camera);
    terrain_streaming_system(&mut world, camera);
    assert_eq!(
        world.get_component::<TerrainTile>(child).unwrap().state,
        TileState::Active
    );

    // Remove tile (0, 0) from TerrainData.
    assert!(acacia_loader::engine::handle_reload_with(
        &data_handle,
        make_data(BTreeMap::new())
    ));
    terrain_streaming_system(&mut world, camera);
    let tile = world.get_component::<TerrainTile>(child).unwrap();
    assert_eq!(tile.state, TileState::Unloaded);
    assert!(tile.tile_data.is_none());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mismatched_tile_resolution_stays_non_active_and_recovers_on_reload() {
    use acacia_asset::{ImportTarget, ProjectImportStore};
    use acacia_loader::development::mount_project_imports;

    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    // TerrainData expects 5x5 R32Float, but tile on disk is 9x9 R32Float.
    let wrong_bytes = encode_constant_height_tile(UVec2::ZERO, 9, 12.0);
    let tile_id = publish_tile_to_store(project.path(), &target, "assets/t00.terrain-tile", &wrong_bytes);

    let mut server = AssetServer::new();
    server.register_loader(TerrainTileDataLoader);
    mount_project_imports(
        &mut server,
        std::sync::Arc::new(ProjectImportStore::open(project.path()).unwrap()),
        target.clone(),
    )
    .unwrap();

    let terrain_data = make_test_terrain_data(
        UVec2::new(1, 1),
        (-100.0, 100.0),
        5,
        HeightmapFormat::R32Float,
        BTreeMap::from([([0, 0], tile_id)]),
    );
    let data_handle = Handle::from_loaded(AssetId::new(), std::sync::Arc::new(terrain_data));

    let mut world = World::new();
    register_components(&mut world);
    world.insert_resource(server);
    let terrain = world.spawn();
    world.add_component(terrain, Terrain3D::default().with_terrain_data_handle(data_handle));

    let camera = Vec3::new(32.0, 0.0, 32.0);
    terrain_streaming_system(&mut world, camera);
    let child = world.get_component::<Children>(terrain).unwrap().0[0];
    let tile_handle = world
        .get_component::<TerrainTile>(child)
        .unwrap()
        .tile_data
        .clone()
        .unwrap();
    {
        let server = world.resource::<AssetServer>();
        wait_for_loaded(&tile_handle, &server);
    }

    // Mismatched resolution must NOT promote to Loaded or Active.
    terrain_streaming_system(&mut world, camera);
    terrain_streaming_system(&mut world, camera);
    assert_eq!(
        world.get_component::<TerrainTile>(child).unwrap().state,
        TileState::Loading
    );

    // Reimport with matching 5x5 resolution -> recovers without moving!
    let matching_bytes = encode_constant_height_tile(UVec2::ZERO, 5, 33.0);
    publish_tile_to_store(project.path(), &target, "assets/t00.terrain-tile", &matching_bytes);
    {
        let mut server = world.resource_mut::<AssetServer>();
        mount_project_imports(
            &mut server,
            std::sync::Arc::new(ProjectImportStore::open(project.path()).unwrap()),
            target.clone(),
        )
        .unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        {
            let server = world.resource::<AssetServer>();
            server.process_dependencies();
            let _ = server.drain_events();
        }
        if tile_handle
            .get()
            .is_some_and(|td| acacia_terrain::engine::terrain3d::terrain_tile_data_hole_mask(&td).resolution() == 5)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for reloaded matching tile"
        );
        std::thread::sleep(Duration::from_millis(5));
    }

    terrain_streaming_system(&mut world, camera);
    terrain_streaming_system(&mut world, camera);
    let tile = world.get_component::<TerrainTile>(child).unwrap();
    assert_eq!(tile.state, TileState::Active);
    let height = acacia_terrain::TerrainSurface::new(&world.get_component::<Terrain3D>(terrain).unwrap(), [tile])
        .and_then(|s| s.height(camera));
    assert_eq!(height, Some(33.0));
}

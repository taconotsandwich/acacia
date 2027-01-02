use super::*;
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Quaternion, Vector3};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_loader::{AssetLoaderPlugin, Handle};
use glam::UVec2;

use crate::components::{StreamingConfig, Terrain3D, TerrainStreamingSource, TerrainTile, TileState};
use crate::data::TerrainData;

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(TerrainPlugin3D);
    // `Parent`/`Children` are normally registered by `NodePlugin`,
    // but we don't depend on it here.
    app.world.register_component::<Children>("Children");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app
}

fn spawn_terrain(app: &mut App, grid: UVec2, tile_world_size: f32) {
    let mut tiles = std::collections::BTreeMap::new();
    for y in 0..grid.y {
        for x in 0..grid.x {
            tiles.insert([x, y], AssetId::new());
        }
    }
    let data = TerrainData {
        grid_size: grid,
        tile_world_size,
        height_range: (0.0, 100.0),
        heightmap_resolution: 5,
        splatmap_resolution: 4,
        layers: Vec::new(),
        heightmap_format: acacia_core::HeightmapFormat::R16Unorm,
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_filter: acacia_ecs::CollisionFilter::new(u32::MAX, u32::MAX),
        tiles,
    };
    let terrain_entity = app.world.spawn();
    app.world.add_component(
        terrain_entity,
        Terrain3D {
            terrain_data: Handle::from_loaded(AssetId::new(), std::sync::Arc::new(data)),
            grid_size: grid,
            tile_world_size,
            world_origin_xz: glam::Vec2::ZERO,
            streaming_config: StreamingConfig {
                load_distance: 1_000.0,
                hysteresis_margin: 100.0,
                memory_budget_mb: 512,
                max_concurrent_loads: u32::MAX,
                mip_streaming: true,
            },
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        },
    );
}

fn spawn_source(app: &mut App, position: Vec3, enabled: bool) {
    let entity = app.world.spawn();
    app.world.add_component(entity, TerrainStreamingSource {});
    app.world
        .set_component_enabled::<TerrainStreamingSource>(entity, enabled);
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
}

#[test]
fn plugin_registers_terrain_components() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(TerrainPlugin3D);
    // If components are not registered, spawning + add_component
    // panics. Probe with TerrainTile (the simplest one).
    let e = app.world.spawn();
    app.world.add_component(e, TerrainTile::unloaded(UVec2::new(0, 0)));
    assert!(app.world.get_component::<TerrainTile>(e).is_some());
    app.world.add_component(e, TerrainStreamingSource::default());
    assert!(app.world.get_component::<TerrainStreamingSource>(e).is_some());
}

#[cfg(feature = "physics-3d")]
#[test]
fn plugin_registers_what_the_collider_sync_adds_to_a_tile() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(TerrainPlugin3D);
    let tile = app.world.spawn();
    app.world.add_component(tile, TerrainCollider);
    app.world.add_component(tile, Collider3D::default());
    app.world.add_component(tile, Transform3D::identity());
    assert!(app.world.get_component::<Transform3D>(tile).is_some());
}

#[cfg(not(feature = "render-3d"))]
#[test]
fn runtime_only_plugin_omits_the_gpu_release_queue() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(TerrainPlugin3D);

    assert!(
        app.world
            .get_resource::<crate::streaming::TerrainGpuReleaseQueue>()
            .is_none()
    );
}

#[test]
fn plugin_registers_tile_loader() {
    // Exercise the loader through `load_from_bytes`: if it is not
    // registered, the handle finishes with `NoLoaderRegistered`.
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(TerrainPlugin3D);

    let server = app.world.resource::<AssetServer>();

    // Empty tile blob is invalid input, but reaching
    // `AssetError::Deserialize` proves the loader was invoked
    // (vs. `AssetError::NoLoader`).
    let bad = server.load_from_bytes::<crate::data::TerrainTileData>(AssetId::new(), &[]);
    assert!(matches!(bad.state(), acacia_core::AssetState::Failed));
    let err = acacia_loader::engine::handle_error(&bad).expect("loader returned an error");
    assert!(
        matches!(&*err, acacia_loader::error::AssetError::Deserialize(_)),
        "expected AssetError::Deserialize from TerrainTileDataLoader (proving the \
         loader was registered and invoked), got: {err:?}"
    );
}

#[test]
fn plugin_registers_terrain_data_loader() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(TerrainPlugin3D);

    let server = app.world.resource::<AssetServer>();
    let bad = server.load_from_bytes::<crate::data::TerrainData>(AssetId::new(), &[]);
    assert!(matches!(bad.state(), acacia_core::AssetState::Failed));
    let err = acacia_loader::engine::handle_error(&bad).expect("loader returned an error");
    assert!(
        matches!(&*err, acacia_loader::error::AssetError::Deserialize(_)),
        "expected AssetError::Deserialize from TerrainDataLoader, got: {err:?}"
    );
}

#[test]
fn plugin_without_source_does_not_assume_origin() {
    // This tile is well inside the old implicit-origin load radius. With
    // no explicit source it must remain unloaded.
    let mut app = make_app();
    spawn_terrain(&mut app, UVec2::new(1, 1), 256.0);

    app.run_once();

    // Find the single tile child.
    let terrain_entity = find_terrain_entity(&app);
    let children = app.world.get_component::<Children>(terrain_entity).unwrap();
    assert_eq!(children.0.len(), 1);
    let tile = app.world.get_component::<TerrainTile>(children.0[0]).unwrap();
    assert_eq!(tile.state, TileState::Unloaded);
}

#[test]
fn plugin_streams_around_multiple_explicit_sources() {
    let mut app = make_app();
    spawn_terrain(&mut app, UVec2::new(3, 1), 100.0);
    let terrain_entity = find_terrain_entity(&app);
    let mut terrain = app.world.get_component_mut::<Terrain3D>(terrain_entity).unwrap();
    terrain.streaming_config.load_distance = 25.0;
    terrain.streaming_config.hysteresis_margin = 10.0;

    spawn_source(&mut app, Vec3::new(50.0, 0.0, 50.0), true);
    spawn_source(&mut app, Vec3::new(250.0, 0.0, 50.0), true);
    // Neither a disabled source nor a malformed transform may activate
    // the middle tile.
    spawn_source(&mut app, Vec3::new(150.0, 0.0, 50.0), false);
    spawn_source(&mut app, Vec3::new(f32::NAN, 0.0, 50.0), true);

    app.run_once();

    let children = app.world.get_component::<Children>(terrain_entity).unwrap();
    let mut states = children
        .0
        .iter()
        .map(|entity| {
            let tile = app.world.get_component::<TerrainTile>(*entity).unwrap();
            (tile.coord.x, tile.state)
        })
        .collect::<Vec<_>>();
    states.sort_by_key(|(x, _)| *x);
    assert_eq!(
        states,
        vec![
            (0, TileState::Loading),
            (1, TileState::Unloaded),
            (2, TileState::Loading),
        ]
    );
}

#[cfg(feature = "render-3d")]
#[test]
fn plugin_drives_2x2_grid_into_loading_state() {
    // Smoke-tests the plugin's schedule end to end: spawn a 2x2
    // terrain, place a streaming source at the grid centre, run one frame,
    // and assert every tile entered the load pipeline.
    //
    // Full promotion to `Active` requires the upload system slice to
    // consume the loaded asset. The synthetic handle here never
    // resolves, so tiles sit at `Loading`; the corresponding
    // `Active`-state test arrives with the upload-system slice (see
    // TerrainPlugin3D module docs for the deferred dependency).
    let mut app = make_app();
    let tile_size = 256.0;
    spawn_terrain(&mut app, UVec2::new(2, 2), tile_size);
    // Source at the centre of the 2x2 grid (4 tiles, total
    // 512x512, centre at (256, 256) on the XZ plane).
    spawn_source(&mut app, Vec3::new(256.0, 0.0, 256.0), true);

    app.run_once();

    let terrain_entity = find_terrain_entity(&app);
    let children = app.world.get_component::<Children>(terrain_entity).unwrap();
    assert_eq!(children.0.len(), 4, "spawn_tiles should create 4 children");

    // Every tile within load_distance has been pushed into the
    // load pipeline (Loading, since the synthetic handle never
    // resolves in this test harness).
    for child in children.0.iter().copied() {
        let tile = app.world.get_component::<TerrainTile>(child).unwrap();
        assert_eq!(
            tile.state,
            TileState::Loading,
            "tile {:?} should be Loading after one streaming tick",
            tile.coord
        );
        assert!(tile.tile_data.is_some());
    }
}

#[test]
fn plugin_skips_loader_registration_without_asset_server() {
    // Embedder forgot AssetLoaderPlugin; TerrainPlugin3D should log
    // and continue (no panic). Component registration still
    // works, and the schedule must survive at least one tick
    // (streaming/collider sync are no-ops with no terrains and no
    // camera).
    let mut app = App::new();
    app.add_plugin(TerrainPlugin3D);
    // Registering hierarchy components so the schedule's exclusive
    // systems can borrow them if needed.
    app.world.register_component::<Children>("Children");
    app.world.register_component::<Parent>("Parent");
    let e = app.world.spawn();
    app.world.add_component(e, TerrainTile::unloaded(UVec2::new(0, 0)));
    assert!(app.world.get_component::<TerrainTile>(e).is_some());
    // Exercise the schedule end to end: the streaming and
    // collider-sync systems must not panic when the asset server
    // is absent.
    app.run_once();
}

fn find_terrain_entity(app: &App) -> acacia_core::Entity {
    let tid = acacia_core::ComponentTypeId::of::<Terrain3D>();
    for table in app.world.archetypes().tables() {
        if !table.has_component(tid) {
            continue;
        }
        if let Some(e) = table.rows().next().map(|(_, entity)| entity) {
            return e;
        }
    }
    panic!("no terrain entity in world");
}

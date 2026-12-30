use super::*;
use acacia_core::AssetId;
use acacia_ecs::hierarchy::Children;

fn config_at(load_distance: f32, hysteresis_margin: f32) -> StreamingConfig {
    let defaults = StreamingConfig::default();
    StreamingConfig {
        load_distance,
        hysteresis_margin,
        memory_budget_mb: 512,
        // Use the default so transition tests that only care
        // about distance/state are not silently throttled.
        max_concurrent_loads: defaults.max_concurrent_loads,
        mip_streaming: defaults.mip_streaming,
        auto_save: defaults.auto_save,
    }
}

fn terrain_with(grid: UVec2, tile_world_size: f32, config: StreamingConfig) -> Terrain3D {
    Terrain3D {
        terrain_data: Handle::<TerrainData>::new(AssetId::new()),
        grid_size: grid,
        tile_world_size,
        world_origin_xz: glam::Vec2::ZERO,
        streaming_config: config,
        clipmap_levels: 6,
        clipmap_base_resolution: 64,
        collision_resolution: 0,
    }
}

fn register(world: &mut World) {
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<Children>("Children");
    world.register_component::<acacia_ecs::hierarchy::Parent>("Parent");
}

fn stub_tile_data(coord: UVec2) -> TerrainTileData {
    TerrainTileData {
        coord,
        heightmap: Vec::new(),
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: crate::hole_mask::HoleMask::new(8),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    }
}

// -----------------------------------------------------------------
// Memory-budget eviction (failure mode)
// -----------------------------------------------------------------

fn terrain_with_loaded_data(
    grid: UVec2,
    tile_world_size: f32,
    budget_mb: u32,
    heightmap_resolution: u32,
    layer_count: usize,
) -> Terrain3D {
    let data = TerrainData {
        grid_size: grid,
        tile_world_size,
        height_range: (0.0, 10.0),
        heightmap_resolution,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: heightmap_resolution,
        layers: (0..layer_count).map(stub_layer).collect(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_filter: acacia_ecs::CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        },
        tiles: std::collections::BTreeMap::new(),
        tile_path_prefix: String::new(),
    };
    let id = AssetId::new();
    let handle = Handle::<TerrainData>::new(id);
    // set_loaded requires Loading -> Loaded; transition explicitly.
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, data);
    Terrain3D {
        terrain_data: handle,
        grid_size: grid,
        tile_world_size,
        world_origin_xz: glam::Vec2::ZERO,
        streaming_config: StreamingConfig {
            load_distance: 100_000.0,
            hysteresis_margin: 10_000.0,
            memory_budget_mb: budget_mb,
            // Eviction tests want every tile straight to Active: a cap
            // no grid here reaches lets every tile load in one tick.
            max_concurrent_loads: u32::MAX,
            mip_streaming: true,
            auto_save: false,
        },
        clipmap_levels: 6,
        clipmap_base_resolution: 64,
        collision_resolution: 0,
    }
}

fn stub_layer(index: usize) -> crate::layer::TerrainLayer {
    use acacia_image::Texture;
    crate::layer::TerrainLayer::new(
        format!("Stub{index}"),
        Handle::<Texture>::new(AssetId::new()),
        glam::Vec2::new(8.0, 8.0),
    )
}

fn force_all_active(world: &mut World, terrain_entity: Entity) {
    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap_or_default();
    for child in children {
        let mut tile = world
            .get_component::<TerrainTile>(child)
            .map(|tile| tile.clone())
            .unwrap();
        tile.state = TileState::Active;
        let handle = Handle::<TerrainTileData>::new(AssetId::new());
        // set_loaded requires Loading -> Loaded.
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(&handle, stub_tile_data(tile.coord));
        tile.tile_data = Some(handle);
        world.add_component(child, tile);
    }
}

#[test]
fn collects_only_an_enabled_terrain_on_an_active_entity() {
    let mut world = World::new();
    register(&mut world);
    let spawn = |world: &mut World| {
        let entity = world.spawn();
        world.add_component(entity, terrain_with(UVec2::ONE, 1.0, config_at(10.0, 1.0)));
        entity
    };
    let collected = spawn(&mut world);
    let disabled = spawn(&mut world);
    world.set_component_enabled::<Terrain3D>(disabled, false);
    let inactive = spawn(&mut world);
    world.set_active(inactive, false);

    assert_eq!(collect_terrain_entities(&world), vec![collected]);
}

#[test]
fn camera_tile_distance_is_planar_and_ignores_the_source_height() {
    for height in [-50.0, 0.0, 300.0] {
        let distance = camera_tile_xz_distance(Vec3::new(4.0, height, 5.0), (1.0, 1.0));
        assert!((distance - 5.0).abs() < 1e-5, "at height {height}: {distance}");
    }
}

#[path = "transitions.rs"]
mod transitions;

#[path = "budgets.rs"]
mod budgets;

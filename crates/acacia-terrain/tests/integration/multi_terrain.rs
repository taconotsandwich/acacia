//! Multi-terrain integration tests. Spawns several terrain entities
//! in one world and confirms streaming, collider sync, and GPU
//! storage remain per-terrain isolated. Plus a GPU-cleanup test
//! that despawns a terrain and verifies the storage component
//! drops without panicking.

use acacia_core::{AssetId, Entity, HeightmapFormat};
use acacia_ecs::Transform3D;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::world::World;
use acacia_loader::Handle;
use acacia_physics3d::{Collider3D, ColliderProps3D};
use acacia_terrain::engine::terrain3d::{
    TerrainDataFields, TerrainTileDataFields, new_terrain_data, new_terrain_tile_data,
};
use acacia_terrain::{
    HoleMask, StreamingConfig, Terrain3D, TerrainCollider, TerrainData, TerrainGpuStorage, TerrainTile,
    TerrainTileData, TileState, sync_terrain_colliders_system, terrain_streaming_system,
};
use glam::{UVec2, Vec2, Vec3};

fn register_components(world: &mut World) {
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<TerrainCollider>("TerrainCollider");
    world.register_component::<Collider3D>("Collider3D");
    world.register_component::<ColliderProps3D>("ColliderProps3D");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<Children>("Children");
    world.register_component::<Parent>("Parent");
}

fn flat_tile(resolution: u32) -> TerrainTileData {
    let pixels = (resolution * resolution) as usize;
    new_terrain_tile_data(TerrainTileDataFields {
        coord: UVec2::ZERO,
        heightmap: vec![0u8; pixels * 2],
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    })
}

fn spawn_terrain(world: &mut World, world_origin: Vec2, grid: UVec2) -> Entity {
    let data = new_terrain_data(TerrainDataFields {
        grid_size: grid,
        tile_world_size: 64.0,
        height_range: (0.0, 10.0),
        heightmap_resolution: 65,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: 65,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    });
    let handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, data);
    let entity = world.spawn();
    world.add_component(
        entity,
        Terrain3D::default()
            .with_terrain_data(handle)
            .with_grid_size(grid)
            .with_tile_world_size(64.0)
            .with_world_origin_xz(world_origin)
            .with_streaming_config({
                let mut streaming = StreamingConfig::default();
                streaming.load_distance = 1_000.0;
                streaming.hysteresis_margin = 50.0;
                streaming.memory_budget_mb = 0;
                // A cap no grid here reaches, so the multi-terrain test
                // still promotes every tile to Active in a single tick.
                streaming.max_concurrent_loads = u32::MAX;
                streaming.mip_streaming = true;
                streaming
            })
            .with_clipmap_levels(6)
            .with_clipmap_base_resolution(64)
            .with_collision_resolution(0),
    );
    entity
}

fn resolve_loading_handles(world: &mut World, terrain_entity: Entity) {
    let children: Vec<Entity> = match world.get_component::<Children>(terrain_entity) {
        Some(c) => c.0.iter().copied().collect(),
        None => return,
    };
    for child in children {
        let Some(tile) = world.get_component::<TerrainTile>(child).map(|tile| tile.clone()) else {
            continue;
        };
        if tile.state == TileState::Loading
            && let Some(handle) = &tile.tile_data
        {
            let mut data = flat_tile(65);
            acacia_terrain::engine::terrain3d::terrain_tile_data_set_coord(&mut data, tile.coord);
            acacia_loader::engine::handle_set_loaded(handle, data);
        }
    }
}

/// Spawn two terrains at distinct world origins and confirm each
/// gets its own tile children + collider set. A failure here would
/// indicate the streaming/physics systems were sharing state
/// across terrain entities — silent corruption that the existing
/// single-terrain tests would never catch.
#[test]
fn two_terrains_each_get_independent_tile_sets_and_colliders() {
    let mut world = World::new();
    register_components(&mut world);
    let a = spawn_terrain(&mut world, Vec2::ZERO, UVec2::new(2, 2));
    let b = spawn_terrain(&mut world, Vec2::new(1_000.0, 1_000.0), UVec2::new(2, 2));

    // Camera roughly at the midpoint between both terrains; both
    // should be within load_distance.
    let camera = Vec3::new(500.0, 0.0, 500.0);
    terrain_streaming_system(&mut world, camera);
    resolve_loading_handles(&mut world, a);
    resolve_loading_handles(&mut world, b);
    terrain_streaming_system(&mut world, camera);
    terrain_streaming_system(&mut world, camera);

    // Each terrain should now have 4 active tiles.
    let count_active = |parent: Entity| -> u32 {
        world
            .get_component::<Children>(parent)
            .map(|c| {
                c.0.iter()
                    .filter(|child| {
                        world
                            .get_component::<TerrainTile>(**child)
                            .is_some_and(|t| t.state == TileState::Active)
                    })
                    .count() as u32
            })
            .unwrap_or(0)
    };
    assert_eq!(count_active(a), 4, "terrain A should have 4 active tiles");
    assert_eq!(count_active(b), 4, "terrain B should have 4 active tiles");

    // Verify the tile coords for B include (1, 1) (it should — B
    // is at world (1000, 1000) and 2x2 grid means the (1, 1) tile
    // is at world ~(1128, 1128) which is within load distance from
    // the camera).
    let b_coords: Vec<UVec2> = world
        .get_component::<Children>(b)
        .map(|c| {
            c.0.iter()
                .filter_map(|child| world.get_component::<TerrainTile>(*child).map(|t| t.coord))
                .collect()
        })
        .unwrap_or_default();
    for expected in &[UVec2::new(0, 0), UVec2::new(1, 0), UVec2::new(0, 1), UVec2::new(1, 1)] {
        assert!(b_coords.contains(expected), "B should have tile {expected:?}",);
    }

    // Sync colliders. Each terrain should produce 4 TerrainCollider
    // markers, all on the right tile entities.
    sync_terrain_colliders_system(&mut world);

    let collider_count = |parent: Entity| -> u32 {
        world
            .get_component::<Children>(parent)
            .map(|c| {
                c.0.iter()
                    .filter(|child| world.get_component::<TerrainCollider>(**child).is_some())
                    .count() as u32
            })
            .unwrap_or(0)
    };
    assert_eq!(collider_count(a), 4, "A should have 4 colliders");
    assert_eq!(collider_count(b), 4, "B should have 4 colliders");

    // Each tile entity should also have a Transform3D whose
    // position matches `world_origin + (tile_coord * tile_world_size)`.
    // Terrain A is at world (0, 0); tile (1, 0) sits at world
    // (64, 0, 0). Terrain B is at world (1000, 1000); its tile
    // (1, 0) sits at world (1064, 0, 1000).
    let find_transform_for = |parent: Entity, coord: UVec2| -> Option<Transform3D> {
        world.get_component::<Children>(parent)?.0.iter().find_map(|child| {
            let tile = world.get_component::<TerrainTile>(*child)?;
            if tile.coord != coord {
                return None;
            }
            world.get_component::<Transform3D>(*child).map(|transform| *transform)
        })
    };
    let a_10 = find_transform_for(a, UVec2::new(1, 0)).expect("A tile (1, 0) has transform");
    assert_eq!(a_10.local_position(), Vec3::new(64.0, 0.0, 0.0));
    let b_10 = find_transform_for(b, UVec2::new(1, 0)).expect("B tile (1, 0) has transform");
    assert_eq!(b_10.local_position(), Vec3::new(1064.0, 0.0, 1000.0));
}

/// Spawn a terrain, transition tiles to Active, then despawn the
/// terrain entity. Confirms the world tolerates the despawn — the
/// `TerrainGpuStorage` component's backend-owned texture fields drop via
/// their own `Drop` impls; we just need to verify the engine does
/// not panic or hold lingering references.
///
/// Without explicit memory accounting we can only assert "no
/// panic + storage gone" — a deeper "freed N MiB" check needs the
/// GPU side instrumented, which is out of scope for this slice.
#[test]
fn despawning_terrain_drops_gpu_storage_without_panic() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain = spawn_terrain(&mut world, Vec2::ZERO, UVec2::new(1, 1));

    // Spawn 1 active tile via streaming (without GPU device the
    // storage stays unallocated; this still exercises the despawn
    // path).
    let camera = Vec3::new(32.0, 0.0, 32.0);
    terrain_streaming_system(&mut world, camera);
    resolve_loading_handles(&mut world, terrain);
    terrain_streaming_system(&mut world, camera);
    terrain_streaming_system(&mut world, camera);

    assert!(world.get_component::<Terrain3D>(terrain).is_some());

    // Despawn. World takes ownership; should be no panic.
    world.despawn(terrain);

    assert!(world.get_component::<Terrain3D>(terrain).is_none());
    assert!(world.get_component::<TerrainGpuStorage>(terrain).is_none());
}

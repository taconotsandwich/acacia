//! Phase Gate integration tests (spec the design notes §15 lines
//! 1846-1852): drive a terrain through the streaming -> collider
//! pipeline end-to-end and assert the Phase Gate's collider-related
//! invariants.
//!
//! Each test pushes a fresh `World` (without going through the
//! plugin schedule) so the wiring is testable in isolation —
//! invoking `terrain_streaming_system` and
//! `sync_terrain_colliders_system` by hand around manual handle
//! transitions. The harness mirrors the per-test fixtures used in
//! `streaming.rs::tests`.

use acacia_core::{AssetId, Entity};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::world::World;
use acacia_loader::Handle;
use acacia_physics::{Collider, ColliderProps, Layers};
use acacia_terrain::{
    sync_terrain_colliders_system, terrain_streaming_system, HeightmapFormat, StreamingConfig,
    Terrain, TerrainCollider, TerrainData, TerrainTile, TerrainTileData, TileState,
};
use glam::{UVec2, Vec3};

fn flat_tile(resolution: u32) -> TerrainTileData {
    let pixels = (resolution * resolution) as usize;
    TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: vec![0u8; pixels * 2],
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: acacia_terrain::HoleMask::new(resolution),
        detail_density: Vec::new(),
    }
}

fn terrain_with_loaded_data(grid: UVec2, tile_world_size: f32, resolution: u32) -> Terrain {
    let data = TerrainData {
        grid_size: grid,
        tile_world_size,
        height_range: (0.0, 10.0),
        heightmap_resolution: resolution,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: resolution,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    };
    let handle = Handle::<TerrainData>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(data);
    Terrain {
        terrain_data: handle,
        grid_size: grid,
        tile_world_size,
        world_origin_xz: glam::Vec2::ZERO,
        streaming_config: StreamingConfig {
            load_distance: 100_000.0,
            hysteresis_margin: 10_000.0,
            memory_budget_mb: 0, // No eviction during the integration.
            // Unlimited concurrent loads — the collider integration
            // wants every tile to advance to Active in one tick.
            max_concurrent_loads: 0,
            mip_streaming: true,
        },
        clipmap_levels: 6,
        clipmap_base_resolution: 64,
        collision_resolution: 0,
    }
}

fn register_components(world: &mut World) {
    world.register_component::<Terrain>("Terrain");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<TerrainCollider>("TerrainCollider");
    world.register_component::<Collider>("Collider");
    world.register_component::<ColliderProps>("ColliderProps");
    world.register_component::<Layers>("Layers");
    world.register_component::<acacia_ecs::transform::LocalTransform>("LocalTransform");
    world.register_component::<Children>("Children");
    world.register_component::<Parent>("Parent");
}

/// Walk every `Loading` tile and resolve its handle to the stub
/// tile data. Mirrors the asset-loader system's behaviour for
/// tests; the real implementation lands when the asset I/O is
/// wired.
fn resolve_loading_handles(world: &mut World, terrain_entity: Entity) {
    let children: Vec<Entity> = match world.get_component::<Children>(terrain_entity) {
        Some(c) => c.0.iter().copied().collect(),
        None => return,
    };
    for child in children {
        let Some(tile) = world.get_component::<TerrainTile>(child).cloned() else {
            continue;
        };
        if tile.state == TileState::Loading {
            if let Some(handle) = &tile.tile_data {
                let mut data = flat_tile(513);
                data.coord = tile.coord;
                handle.set_loaded(data);
            }
        }
    }
}

/// Spec §15 line 1846-1848: load a `TerrainData` asset with a 2x2
/// tile grid (513-vertex heightmap, no layers, no holes). Assert
/// the streaming system spawns 4 `TerrainTile` children, all
/// transition through Loading -> Loaded -> Active, and 4
/// `TerrainCollider` components are created.
#[test]
fn two_by_two_grid_reaches_four_active_colliders() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        terrain_with_loaded_data(UVec2::new(2, 2), 256.0, 513),
    );

    // Tick 1: spawn tiles, drive every Unloaded tile to Loading.
    // Camera at the grid centre so all four tiles are within
    // load_distance.
    let camera_centre = Vec3::new(256.0, 0.0, 256.0);
    terrain_streaming_system(&mut world, camera_centre);
    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .expect("streaming should have spawned children");
    assert_eq!(
        children.len(),
        4,
        "spawn_tiles_for_terrain produced wrong count"
    );
    for child in &children {
        let tile = world.get_component::<TerrainTile>(*child).unwrap();
        assert_eq!(tile.state, TileState::Loading);
        assert!(tile.tile_data.is_some());
    }

    // Resolve every handle to a stub tile so the next streaming
    // tick can promote Loading -> Loaded -> Active.
    resolve_loading_handles(&mut world, terrain_entity);

    // Tick 2: promote to Loaded.
    terrain_streaming_system(&mut world, camera_centre);
    for child in &children {
        let tile = world.get_component::<TerrainTile>(*child).unwrap();
        assert_eq!(tile.state, TileState::Loaded);
    }

    // Tick 3: promote to Active.
    terrain_streaming_system(&mut world, camera_centre);
    for child in &children {
        let tile = world.get_component::<TerrainTile>(*child).unwrap();
        assert_eq!(tile.state, TileState::Active);
    }

    // Run the collider sync — should produce one TerrainCollider
    // marker + one Collider on every Active tile.
    sync_terrain_colliders_system(&mut world);
    for child in &children {
        let collider = world.get_component::<TerrainCollider>(*child);
        assert!(
            collider.is_some(),
            "tile {:?} missing TerrainCollider after sync",
            world.get_component::<TerrainTile>(*child).unwrap().coord,
        );
        let rapier_collider = world.get_component::<Collider>(*child);
        assert!(
            rapier_collider.is_some(),
            "tile {:?} missing Rapier Collider after sync",
            world.get_component::<TerrainTile>(*child).unwrap().coord,
        );
    }
}

/// Spec §15 line 1850-1852: with all 4 tiles Active, move the
/// camera past `unload_distance` for tile (1, 1) only. Assert
/// the far tile transitions back to Unloaded AND its
/// `TerrainCollider` is removed.
#[test]
fn camera_move_past_unload_removes_collider_for_far_tile() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = world.spawn();
    let mut terrain = terrain_with_loaded_data(UVec2::new(2, 2), 256.0, 513);
    // Tighter band so we can drive only the far tile out.
    terrain.streaming_config.load_distance = 200.0;
    terrain.streaming_config.hysteresis_margin = 50.0;
    world.add_component(terrain_entity, terrain);

    // Reach Active for all 4 tiles.
    let camera_centre = Vec3::new(256.0, 0.0, 256.0);
    terrain_streaming_system(&mut world, camera_centre);
    resolve_loading_handles(&mut world, terrain_entity);
    terrain_streaming_system(&mut world, camera_centre);
    terrain_streaming_system(&mut world, camera_centre);
    sync_terrain_colliders_system(&mut world);

    // Identify the (1, 1) tile and its collider state pre-move.
    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap();
    let far_tile = children
        .iter()
        .copied()
        .find(|c| world.get_component::<TerrainTile>(*c).unwrap().coord == UVec2::new(1, 1))
        .expect("(1, 1) tile entity");
    assert_eq!(
        world.get_component::<TerrainTile>(far_tile).unwrap().state,
        TileState::Active,
    );
    assert!(world.get_component::<TerrainCollider>(far_tile).is_some());

    // Camera at tile (0, 0) centre. Far tile (1, 1) centre is at
    // (384, 384); distance = sqrt((384-128)^2 + (384-128)^2) ~= 362
    // which exceeds unload_distance (200 + 50 = 250).
    let camera_far = Vec3::new(128.0, 0.0, 128.0);
    terrain_streaming_system(&mut world, camera_far);
    let far_state = world.get_component::<TerrainTile>(far_tile).unwrap().state;
    assert_eq!(
        far_state,
        TileState::Unloaded,
        "(1, 1) should have unloaded; got {far_state:?}",
    );

    sync_terrain_colliders_system(&mut world);
    assert!(
        world.get_component::<TerrainCollider>(far_tile).is_none(),
        "collider should be removed when tile transitions to Unloaded",
    );
}

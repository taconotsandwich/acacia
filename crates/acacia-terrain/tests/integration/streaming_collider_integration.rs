//! Integration tests: drive a terrain through the streaming ->
//! collider pipeline end-to-end and assert the collider-related
//! invariants.
//!
//! Each test pushes a fresh `World` (without going through the
//! plugin schedule) so the wiring is testable in isolation —
//! invoking `terrain_streaming_system` and
//! `sync_terrain_colliders_system` by hand around manual handle
//! transitions. The harness mirrors the per-test fixtures used in
//! `streaming.rs::tests`.

use acacia_core::{AssetId, Entity, HeightmapFormat, Vector2};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::world::World;
use acacia_loader::Handle;
use acacia_physics3d::{Collider3D, ColliderShape3D};
use acacia_terrain::engine::terrain3d::TerrainDataHandle;
use acacia_terrain::engine::terrain3d::{
    TerrainDataFields, TerrainTileDataFields, new_terrain_data, new_terrain_tile_data,
};
use acacia_terrain::{
    StreamingConfig, Terrain3D, TerrainCollider, TerrainData, TerrainTile, TerrainTileData, TileState,
    sync_terrain_colliders_system, terrain_streaming_system,
};
use glam::{UVec2, Vec3};

fn flat_tile(resolution: u32) -> TerrainTileData {
    let pixels = (resolution * resolution) as usize;
    new_terrain_tile_data(TerrainTileDataFields {
        coord: UVec2::ZERO,
        heightmap: vec![0u8; pixels * 2],
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: acacia_terrain::HoleMask::new(resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    })
}

fn terrain_with_loaded_data(grid: UVec2, tile_world_size: f32, resolution: u32) -> Terrain3D {
    let data = new_terrain_data(TerrainDataFields {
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
        collision_filter: acacia_ecs::CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        },
        tiles: std::collections::BTreeMap::new(),
    });
    let handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, data);
    Terrain3D::default()
        .with_terrain_data_handle(handle)
        .with_world_origin_xz(Vector2::ZERO)
        .with_streaming_config(StreamingConfig {
            load_distance: 100_000.0,
            hysteresis_margin: 10_000.0,
            memory_budget_mb: 0, // No eviction during the integration.
            // Unlimited concurrent loads — the collider integration
            // wants every tile to advance to Active in one tick.
            max_concurrent_loads: u32::MAX,
            mip_streaming: true,
        })
        .with_clipmap_levels(6)
        .with_clipmap_base_resolution(64)
        .with_collision_resolution(0)
}

fn register_components(world: &mut World) {
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<TerrainCollider>("TerrainCollider");
    world.register_component::<Collider3D>("Collider3D");
    world.register_component::<acacia_ecs::Transform3D>("Transform3D");
    world.register_component::<Children>("Children");
    world.register_component::<Parent>("Parent");
}

/// Walk every `Loading` tile and resolve its handle to the stub
/// tile data. Mirrors the asset-loader system's behaviour for
/// tests; the real implementation lands when the asset I/O is
/// wired.
fn resolve_loading_handles(world: &mut World, terrain_entity: Entity) {
    let resolution = world
        .get_component::<Terrain3D>(terrain_entity)
        .and_then(|terrain| terrain.terrain_data_handle().get())
        .map_or(513, |data| {
            acacia_terrain::engine::terrain3d::terrain_data_heightmap_resolution(&data)
        });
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
            let mut data = flat_tile(resolution);
            acacia_terrain::engine::terrain3d::terrain_tile_data_set_coord(&mut data, tile.coord);
            acacia_loader::engine::handle_set_loaded(handle, data);
        }
    }
}

/// Load a `TerrainData` asset with a 2x2
/// tile grid (513-vertex heightmap, no layers, no holes). Assert
/// the streaming system spawns 4 `TerrainTile` children, all
/// transition through Loading -> Loaded -> Active, and 4
/// `TerrainCollider` components are created.
#[test]
fn two_by_two_grid_reaches_four_active_colliders() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, terrain_with_loaded_data(UVec2::new(2, 2), 256.0, 513));

    // Tick 1: spawn tiles, drive every Unloaded tile to Loading.
    // Camera at the grid centre so all four tiles are within
    // load_distance.
    let camera_centre = Vec3::new(256.0, 0.0, 256.0);
    terrain_streaming_system(&mut world, camera_centre);
    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .expect("streaming should have spawned children");
    assert_eq!(children.len(), 4, "spawn_tiles_for_terrain produced wrong count");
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
    // marker + one Collider3D on every Active tile.
    sync_terrain_colliders_system(&mut world);
    for child in &children {
        let collider = world.get_component::<TerrainCollider>(*child);
        assert!(
            collider.is_some(),
            "tile {:?} missing TerrainCollider after sync",
            world.get_component::<TerrainTile>(*child).unwrap().coord,
        );
        let rapier_collider = world.get_component::<Collider3D>(*child);
        assert!(
            rapier_collider.is_some(),
            "tile {:?} missing Rapier Collider after sync",
            world.get_component::<TerrainTile>(*child).unwrap().coord,
        );
    }
}

/// With all 4 tiles Active, move the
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
    let mut streaming_config = terrain.streaming_config();
    streaming_config.load_distance = 200.0;
    streaming_config.hysteresis_margin = 50.0;
    terrain.set_streaming_config(streaming_config);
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

// ---------------------------------------------------------------------------
// Stroke-end collider rebuild
// ---------------------------------------------------------------------------
//
// An authoring stroke mutates the in-memory `TerrainTileData` heightmap
// and marks the tile's `dirty_region`. The upload system clears
// `dirty_region` on the next PreRender tick and latches
// `pending_collider_rebuild` on the tile. The physics sync (next
// EarlyUpdate) observes the latch on an `Active`/with-marker tile and
// rebuilds the collider so Rapier sees the post-edit heights.
//
// The tests below drive that cross-frame transition end-to-end against
// a real `World`, without going through the upload system (which needs
// a GPU device). Setting `pending_collider_rebuild = true` directly
// mirrors what the upload system does at the boundary.

/// After an in-place heightmap edit + stroke-end latch, the collider
/// is rebuilt with the new heights. Verified by checking the underlying
/// `ColliderShape3D::Heightfield` payload changed.
#[test]
fn stroke_end_rebuilds_collider_with_new_heights() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, terrain_with_loaded_data(UVec2::new(1, 1), 256.0, 65));

    // Drive the single tile to Active.
    let camera_centre = Vec3::new(128.0, 0.0, 128.0);
    terrain_streaming_system(&mut world, camera_centre);
    resolve_loading_handles(&mut world, terrain_entity);
    terrain_streaming_system(&mut world, camera_centre);
    terrain_streaming_system(&mut world, camera_centre);
    sync_terrain_colliders_system(&mut world);

    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap();
    let tile_entity = children[0];

    // Snapshot the initial collider heights.
    let initial_heights = match world
        .get_component::<Collider3D>(tile_entity)
        .map(|collider| collider.shape().clone())
    {
        Some(ColliderShape3D::Heightfield { heights, .. }) => heights,
        other => panic!("expected initial Heightfield collider, got {other:?}"),
    };
    // All heights start at the height-range minimum (heightmap bytes
    // are zero, R16Unorm decodes 0 to height_range.0 = 0.0).
    assert!(initial_heights[0][0].abs() < 1e-3);

    // Simulate an authoring stroke: rewrite the tile data with new
    // heights (all 0.5 normalised -> ~5.0 world units) via the same
    // clone-and-swap pattern the FFI authoring tools use.
    let tile = world
        .get_component::<TerrainTile>(tile_entity)
        .map(|tile| tile.clone())
        .unwrap();
    let handle = tile.tile_data.as_ref().expect("loaded tile has a handle");
    let mut new_data = handle.get().expect("tile data resolved").as_ref().clone();
    for chunk in acacia_terrain::engine::terrain3d::terrain_tile_data_heightmap_mut(&mut new_data)
        .as_chunks_mut::<2>()
        .0
    {
        let bytes = (u16::MAX / 2).to_le_bytes();
        chunk[0] = bytes[0];
        chunk[1] = bytes[1];
    }
    // The handle is already `Loaded`; `set_loaded` only works on a
    // `Loading` handle. `reload_with` is the hot-swap path the
    // authoring tools use.
    acacia_loader::engine::handle_reload_with(handle, new_data);

    // Latch `pending_collider_rebuild` — the upload system does this
    // after it clears a non-empty dirty_region. Bypassing the upload
    // system here keeps the test GPU-free.
    let mut tile = world
        .get_component::<TerrainTile>(tile_entity)
        .map(|tile| tile.clone())
        .unwrap();
    tile.pending_collider_rebuild = true;
    world.add_component(tile_entity, tile);

    // Run the physics sync — it should observe the latch and rebuild
    // the collider in place.
    sync_terrain_colliders_system(&mut world);

    // The collider's heights must reflect the edit.
    let updated_heights = match world
        .get_component::<Collider3D>(tile_entity)
        .map(|collider| collider.shape().clone())
    {
        Some(ColliderShape3D::Heightfield { heights, .. }) => heights,
        other => panic!("expected rebuilt Heightfield collider, got {other:?}"),
    };
    assert_ne!(
        initial_heights, updated_heights,
        "collider heights should reflect the post-edit heightmap",
    );
    // Mid-range R16Unorm with range (0, 10) decodes to ~5.0.
    assert!(
        (updated_heights[0][0] - 5.0).abs() < 0.1,
        "rebuilt collider should carry the new mid-range height; got {}",
        updated_heights[0][0],
    );
    // The marker stays in place — the rebuild is an in-place swap.
    assert!(world.get_component::<TerrainCollider>(tile_entity).is_some());

    // The latch was cleared by the rebuild path, so a redundant
    // sync tick is a no-op.
    let tile_after = world.get_component::<TerrainTile>(tile_entity).unwrap();
    assert!(
        !tile_after.pending_collider_rebuild,
        "physics sync should clear pending_collider_rebuild after rebuilding",
    );
}

/// A single stroke that spans two adjacent tiles latches both tiles;
/// both colliders are rebuilt on the next physics sync.
#[test]
fn stroke_end_rebuild_covers_multiple_affected_tiles() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, terrain_with_loaded_data(UVec2::new(2, 1), 256.0, 65));

    // Drive both tiles to Active.
    let camera_centre = Vec3::new(256.0, 0.0, 128.0);
    terrain_streaming_system(&mut world, camera_centre);
    resolve_loading_handles(&mut world, terrain_entity);
    terrain_streaming_system(&mut world, camera_centre);
    terrain_streaming_system(&mut world, camera_centre);
    sync_terrain_colliders_system(&mut world);

    let children: Vec<Entity> = world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap();
    assert_eq!(children.len(), 2);

    // Snapshot both initial colliders.
    let initial: Vec<_> = children
        .iter()
        .map(|c| {
            let shape = world
                .get_component::<Collider3D>(*c)
                .map(|collider| collider.shape().clone());
            match shape {
                Some(ColliderShape3D::Heightfield { heights, .. }) => heights,
                other => panic!("expected Heightfield collider, got {other:?}"),
            }
        })
        .collect();

    // Edit + latch both tiles (mimics a stroke crossing the boundary).
    for child in &children {
        let tile = world
            .get_component::<TerrainTile>(*child)
            .map(|tile| tile.clone())
            .unwrap();
        let handle = tile.tile_data.as_ref().unwrap();
        let mut new_data = handle.get().unwrap().as_ref().clone();
        // Two different write values per tile so a mix-up between
        // entities would be visible.
        let raw = if tile.coord.x == 0 { u16::MAX / 4 } else { u16::MAX / 2 };
        for chunk in acacia_terrain::engine::terrain3d::terrain_tile_data_heightmap_mut(&mut new_data)
            .as_chunks_mut::<2>()
            .0
        {
            let bytes = raw.to_le_bytes();
            chunk[0] = bytes[0];
            chunk[1] = bytes[1];
        }
        acacia_loader::engine::handle_reload_with(handle, new_data);

        let mut tile = world
            .get_component::<TerrainTile>(*child)
            .map(|tile| tile.clone())
            .unwrap();
        tile.pending_collider_rebuild = true;
        world.add_component(*child, tile);
    }

    sync_terrain_colliders_system(&mut world);

    // Every collider was rebuilt and the per-tile heights differ as
    // expected.
    for (child, initial_heights) in children.iter().zip(initial.iter()) {
        let updated_heights = match world
            .get_component::<Collider3D>(*child)
            .map(|collider| collider.shape().clone())
        {
            Some(ColliderShape3D::Heightfield { heights, .. }) => heights,
            other => panic!("expected rebuilt Heightfield collider, got {other:?}"),
        };
        assert_ne!(
            *initial_heights,
            updated_heights,
            "collider for tile {:?} should have rebuilt",
            world.get_component::<TerrainTile>(*child).unwrap().coord,
        );
        let tile = world.get_component::<TerrainTile>(*child).unwrap();
        assert!(
            !tile.pending_collider_rebuild,
            "physics sync should clear pending_collider_rebuild after rebuilding tile {:?}",
            tile.coord,
        );
    }
}

// ---------------------------------------------------------------------------
// Script-created tile collider integration
// ---------------------------------------------------------------------------
//
// A tile created through the terrain tile content API
// (`acacia_terrain3d_create_tile`) lands in the *same* resident state a
// streamed tile reaches: `state == Active`, a loaded `tile_data` handle,
// `dirty_region == Some(full)`, and `scripted == true`. The upload
// system latches `pending_collider_rebuild` exactly as it does for
// streamed tiles (the GPU residency path is provenance-agnostic), and
// the physics sync then builds a Rapier heightfield from the
// script-supplied heights. This test reproduces that resident state
// directly (the FFI crate depends on this one, so we cannot call the
// FFI from here) and drives the documented latch + sync, proving a
// script-created tile becomes physics-eligible like any other.

/// Build the resident-tile state `acacia_terrain3d_create_tile` leaves
/// behind: an `Active`, `scripted` tile child whose loaded data carries
/// `raw_height` in every R16Unorm texel, with a full dirty region.
fn spawn_scripted_active_tile(world: &mut World, terrain_entity: Entity, resolution: u32, raw_height: u16) -> Entity {
    let pixels = (resolution * resolution) as usize;
    let mut heightmap = vec![0u8; pixels * 2];
    for chunk in heightmap.as_chunks_mut::<2>().0 {
        let bytes = raw_height.to_le_bytes();
        chunk[0] = bytes[0];
        chunk[1] = bytes[1];
    }
    let data = new_terrain_tile_data(TerrainTileDataFields {
        coord: UVec2::ZERO,
        heightmap,
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: acacia_terrain::HoleMask::new(resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    });
    let handle = Handle::<TerrainTileData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, data);

    let child = world.spawn();
    let mut tile = TerrainTile::unloaded(UVec2::ZERO);
    tile.state = TileState::Active;
    tile.tile_data = Some(handle);
    tile.dirty_region = Some(acacia_terrain::TexelRect::full(resolution));
    tile.scripted = true;
    world.add_component(child, tile);
    // Establish the parent/child hierarchy the upload + physics systems
    // walk (mirrors `acacia_terrain3d_create_tile`'s `set_parent` call).
    world.set_parent(child, terrain_entity);
    child
}

#[test]
fn scripted_tile_gets_a_rebuilt_collider_from_supplied_heights() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = world.spawn();
    world.add_component(terrain_entity, terrain_with_loaded_data(UVec2::new(1, 1), 256.0, 65));

    // A script supplies a tile with all texels mid-range (R16Unorm
    // u16::MAX / 2 -> ~5.0 world units in the (0, 10) range).
    let tile_entity = spawn_scripted_active_tile(&mut world, terrain_entity, 65, u16::MAX / 2);

    // The upload system would latch the rebuild after clearing the full
    // dirty region; mirror that here (keeps the test GPU-free, matching
    // the stroke-end tests above).
    let mut tile = world
        .get_component::<TerrainTile>(tile_entity)
        .map(|tile| tile.clone())
        .unwrap();
    assert!(tile.scripted, "fixture must mark the tile scripted");
    assert_eq!(tile.dirty_region, Some(acacia_terrain::TexelRect::full(65)));
    tile.pending_collider_rebuild = true;
    world.add_component(tile_entity, tile);

    // Physics sync builds the Rapier heightfield from the supplied
    // heights.
    sync_terrain_colliders_system(&mut world);

    assert!(
        world.get_component::<TerrainCollider>(tile_entity).is_some(),
        "scripted tile must get a TerrainCollider marker",
    );
    let heights = match world
        .get_component::<Collider3D>(tile_entity)
        .map(|collider| collider.shape().clone())
    {
        Some(ColliderShape3D::Heightfield { heights, .. }) => heights,
        other => panic!("expected Heightfield collider for scripted tile, got {other:?}"),
    };
    assert!(
        (heights[0][0] - 5.0).abs() < 0.1,
        "collider must carry the script-supplied mid-range height; got {}",
        heights[0][0],
    );
    let tile_after = world.get_component::<TerrainTile>(tile_entity).unwrap();
    assert!(
        !tile_after.pending_collider_rebuild,
        "physics sync should clear the latch after building the collider",
    );
    assert!(
        tile_after.scripted,
        "the scripted provenance marker survives collider construction",
    );
}

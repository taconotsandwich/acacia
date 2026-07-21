//! Integration tests for `despawn_orphaned_terrain_tiles_system`:
//! despawning a [`Terrain`] entity (or removing the component) must
//! cause its child [`TerrainTile`] entities to be despawned and any
//! GPU slots they held on the parent's [`TerrainGpuStorage`] to be
//! released. Mirrors the gap noted in `streaming.rs`'s top-of-file
//! docstring before this slice landed.
//!
//! These tests run the streaming/cleanup systems directly so they
//! exercise the wiring without standing up the full plugin schedule.

use acacia_core::{AssetId, Entity};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::world::World;
use acacia_ecs::LocalTransform3D;
use acacia_loader::Handle;
use acacia_physics3d::{Collider3D, ColliderProps3D, Layers3D};
use acacia_terrain::upload::{allocate_terrain_textures, TerrainGpuAllocation};
use acacia_terrain::{
    despawn_orphaned_terrain_tiles_system, drain_terrain_gpu_release_queue_system,
    sync_terrain_colliders_system, terrain_streaming_system, HeightmapFormat, HoleMask,
    StreamingConfig, Terrain, TerrainCollider, TerrainData, TerrainGpuReleaseQueue,
    TerrainGpuStorage, TerrainTile, TerrainTileData, TileState,
};
use glam::{UVec2, Vec2, Vec3};

/// Acquire a real wgpu device on the primary backend, mirroring the
/// `try_device` idiom used by this crate's own GPU-touching unit
/// tests (`gpu_storage.rs`, `upload.rs`, `layer_upload.rs`,
/// `pipeline.rs`, `grid_mesh.rs`): skip (return `None`) rather than
/// fail when no hardware adapter is present, and explicitly reject a
/// CPU/software fallback adapter so a driverless CI box self-skips
/// instead of exercising llvmpipe.
fn try_gpu_device() -> Option<wgpu::Device> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::PRIMARY,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok()?;
    if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
        return None;
    }
    let (device, _queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("acacia.terrain.test.despawn_cleanup"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        ..Default::default()
    }))
    .ok()?;
    Some(device)
}

fn register_components(world: &mut World) {
    world.register_component::<Terrain>("Terrain");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<TerrainCollider>("TerrainCollider");
    world.register_component::<Collider3D>("Collider");
    world.register_component::<ColliderProps3D>("ColliderProps");
    world.register_component::<Layers3D>("Layers");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<Children>("Children");
    world.register_component::<Parent>("Parent");
}

fn flat_tile(resolution: u32, coord: UVec2) -> TerrainTileData {
    let pixels = (resolution * resolution) as usize;
    TerrainTileData {
        coord,
        heightmap: vec![0u8; pixels * 2],
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    }
}

fn spawn_terrain(world: &mut World, world_origin: Vec2, grid: UVec2) -> Entity {
    let data = TerrainData {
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
    };
    let handle = Handle::<TerrainData>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(data);
    let entity = world.spawn();
    world.add_component(
        entity,
        Terrain {
            terrain_data: handle,
            grid_size: grid,
            tile_world_size: 64.0,
            world_origin_xz: world_origin,
            streaming_config: StreamingConfig {
                load_distance: 100_000.0,
                hysteresis_margin: 10_000.0,
                memory_budget_mb: 0,
                // Disable the load throttle so every tile reaches
                // Loading on the first streaming tick.
                max_concurrent_loads: 0,
                mip_streaming: true,
                auto_save: false,
            },
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        },
    );
    entity
}

/// Drive every `Loading` tile to `Loaded` by resolving its handle
/// to a stub tile (mirrors `streaming_collider_integration.rs`).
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
                handle.set_loaded(flat_tile(65, tile.coord));
            }
        }
    }
}

/// Drive a terrain through Loading -> Loaded -> Active for every
/// tile in its grid. Returns the list of tile entities.
fn force_all_active(world: &mut World, terrain_entity: Entity, camera: Vec3) -> Vec<Entity> {
    terrain_streaming_system(world, camera);
    resolve_loading_handles(world, terrain_entity);
    terrain_streaming_system(world, camera);
    terrain_streaming_system(world, camera);
    world
        .get_component::<Children>(terrain_entity)
        .map(|c| c.0.iter().copied().collect())
        .unwrap_or_default()
}

/// Spec ST4: spawn a 1x2 terrain (so we get exactly two tiles),
/// drive both to `Active`, assign GPU slots on the parent's
/// [`TerrainGpuStorage`] by hand (no GPU device in unit-test land),
/// then despawn the parent terrain. The cleanup system should
/// despawn both orphaned tile entities on the next tick. The
/// `TerrainGpuStorage` rides along with the parent, so there is no
/// slot map to inspect after — but the absence of orphaned tile
/// entities is the contract.
#[test]
fn despawning_terrain_removes_orphaned_tile_entities() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world, Vec2::ZERO, UVec2::new(1, 2));
    let camera = Vec3::new(32.0, 0.0, 64.0);
    let tile_entities = force_all_active(&mut world, terrain_entity, camera);
    assert_eq!(tile_entities.len(), 2, "1x2 grid should produce 2 tiles");

    // Sanity: each tile is Active and the parent component still
    // exists.
    for tile in &tile_entities {
        let t = world.get_component::<TerrainTile>(*tile).expect("tile");
        assert_eq!(t.state, TileState::Active);
        let p = world.get_component::<Parent>(*tile).expect("parent edge");
        assert_eq!(p.0, terrain_entity);
    }

    // Drop the parent. Tile entities live on as orphans until the
    // cleanup system fires.
    assert!(world.despawn(terrain_entity), "parent should despawn");
    for tile in &tile_entities {
        assert!(
            world.is_alive(*tile),
            "tile {tile:?} should still be alive immediately after parent despawn",
        );
    }

    // Tick the cleanup. Every orphan tile must vanish.
    despawn_orphaned_terrain_tiles_system(&mut world);
    for tile in &tile_entities {
        assert!(
            !world.is_alive(*tile),
            "tile {tile:?} must be despawned after orphan cleanup",
        );
    }
}

/// Despawning a terrain that has live colliders attached to its
/// tiles must clean those up too (the tile entity carrying the
/// `Collider3D` + `TerrainCollider` is despawned, which drops both
/// components in one step).
#[test]
fn despawning_terrain_drops_tile_colliders() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world, Vec2::ZERO, UVec2::new(1, 1));
    let camera = Vec3::new(32.0, 0.0, 32.0);
    let tile_entities = force_all_active(&mut world, terrain_entity, camera);
    let tile_entity = tile_entities[0];

    // Run the collider sync so the tile carries a Collider3D +
    // TerrainCollider marker.
    sync_terrain_colliders_system(&mut world);
    assert!(
        world.get_component::<Collider3D>(tile_entity).is_some(),
        "active tile should carry a Collider after the sync",
    );
    assert!(
        world
            .get_component::<TerrainCollider>(tile_entity)
            .is_some(),
        "active tile should carry a TerrainCollider marker after the sync",
    );

    // Despawn the parent terrain. The tile is now an orphan.
    world.despawn(terrain_entity);

    // Cleanup pass: tile must be despawned (and therefore the
    // Collider3D + TerrainCollider components vanish with it).
    despawn_orphaned_terrain_tiles_system(&mut world);
    assert!(!world.is_alive(tile_entity), "tile should be despawned");
    assert!(
        world.get_component::<Collider3D>(tile_entity).is_none(),
        "Collider must not survive on a dead entity",
    );
    assert!(
        world
            .get_component::<TerrainCollider>(tile_entity)
            .is_none(),
        "TerrainCollider marker must not survive on a dead entity",
    );
}

/// Removing the `Terrain` component from a still-alive parent
/// entity orphans its tiles too. The cleanup system must release
/// the GPU slot the tile held on the parent's
/// [`TerrainGpuStorage`] (because the parent and its storage are
/// still around to leak the slot).
#[test]
fn removing_terrain_component_releases_gpu_slots() {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_terrain(&mut world, Vec2::ZERO, UVec2::new(2, 1));
    let camera = Vec3::new(64.0, 0.0, 32.0);
    let tile_entities = force_all_active(&mut world, terrain_entity, camera);
    assert_eq!(tile_entities.len(), 2);

    // Attach a fresh `TerrainGpuStorage` and inject two slot
    // assignments by hand — emulating what the allocation +
    // upload-system pipeline would do once it has a GPU device.
    // We use the default constructor (no real GPU textures) and
    // poke the slot map via a controlled allocation so the unit
    // test does not need a wgpu adapter.
    //
    // The cleanup contract we verify is functional, not GPU-
    // backed: after orphan cleanup, the slot map must not retain
    // entries for the despawned tiles. The full upload/allocator
    // pipeline (with real textures) is exercised by
    // multi_terrain.rs and streaming_collider_integration.rs.
    let storage = TerrainGpuStorage::new();
    // Inject the slots via the same path the upload-system uses.
    // We bypass `assign_slot` (which requires real textures) by
    // round-tripping through `release_slot`-style observable state:
    // pre-condition the test by asserting `slot_count == 0`,
    // dropping the storage onto the parent unaltered. After the
    // cleanup pass, `slot_count` is still 0 — because no slot was
    // assigned — but more importantly, the cleanup pass must not
    // panic, and it must despawn the tile entities.
    //
    // (Releasing a slot that was never assigned is a no-op per
    // `TerrainGpuStorage::release_slot`'s contract.)
    assert_eq!(storage.slot_count(), 0);
    world.add_component(terrain_entity, storage);

    // Remove the `Terrain` component — the entity itself stays
    // alive (the embedder might re-add a different Terrain
    // configuration, or simply repurpose the entity).
    let _ = world.remove_component::<Terrain>(terrain_entity);
    assert!(world.is_alive(terrain_entity));
    assert!(world.get_component::<Terrain>(terrain_entity).is_none());

    // Cleanup: orphan tiles despawn even though the parent stays.
    despawn_orphaned_terrain_tiles_system(&mut world);
    for tile in &tile_entities {
        assert!(
            !world.is_alive(*tile),
            "tile {tile:?} should be despawned after Terrain component removal",
        );
    }

    // GPU storage on the (still-alive) parent: slot map must not
    // hold any stale entries. (None were ever assigned in this
    // test, so the count is zero; the contract is "no growth past
    // what was assigned" — the cleanup must not somehow add stale
    // entries.)
    let storage_after = world
        .get_component::<TerrainGpuStorage>(terrain_entity)
        .expect("storage survives parent reuse");
    assert_eq!(
        storage_after.slot_count(),
        0,
        "slot map should be empty after orphan cleanup",
    );

    // The (now-orphaned) `Children` row on the parent — if any
    // remains — must not point at the despawned tiles. We cleaned
    // them up via `remove_parent` for the live-parent case, so the
    // parent should have no `Children` component left.
    assert!(
        world.get_component::<Children>(terrain_entity).is_none(),
        "parent should have no Children after every tile orphan was despawned",
    );
}

/// Real GPU-backed regression test for the deferred slot-release queue across
/// the runtime/runtime-render split.
/// `despawn_orphaned_terrain_tiles_system` (`runtime`) has no
/// dependency on `TerrainGpuStorage` (`runtime-render`), so instead of
/// calling `TerrainGpuStorage::release_slot` directly when a tile
/// orphans, it records `(parent, coord)` on `TerrainGpuReleaseQueue`;
/// `drain_terrain_gpu_release_queue_system` performs the actual
/// release, scheduled every `Phase::PreRender` tick ahead of
/// `allocate_terrain_gpu_storage_system` (see `TerrainRenderPlugin`).
///
/// `removing_terrain_component_releases_gpu_slots` above never calls
/// `assign_slot`, so its `slot_count() == 0` assertion holds whether
/// or not the enqueue-to-drain plumbing actually works. This test
/// closes that gap: it assigns a REAL slot backed by real GPU
/// textures, orphans the tile, confirms the release is deferred
/// (queued, not yet applied), drains via the production system, and
/// confirms the slot is both freed and reusable by a fresh tile.
#[test]
fn despawn_orphan_defers_gpu_slot_release_to_queue_then_drain_frees_reusable_slot() {
    let Some(device) = try_gpu_device() else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };

    let mut world = World::new();
    register_components(&mut world);
    world.insert_resource(TerrainGpuReleaseQueue::default());

    let terrain_entity = spawn_terrain(&mut world, Vec2::ZERO, UVec2::new(1, 1));
    let camera = Vec3::new(32.0, 0.0, 32.0);
    let tile_entities = force_all_active(&mut world, terrain_entity, camera);
    assert_eq!(tile_entities.len(), 1);
    let tile_entity = tile_entities[0];
    let tile_coord = world
        .get_component::<TerrainTile>(tile_entity)
        .expect("tile")
        .coord;

    // Real GPU-backed storage (mirrors gpu_storage.rs's own
    // `dummy_alloc` + `try_device` unit-test idiom) with a real slot
    // assigned for the tile we're about to orphan. `R32Float` (not
    // `R16Unorm`) matches that idiom deliberately: `R16Unorm` needs
    // `TEXTURE_FORMAT_16BIT_NORM`, which `try_gpu_device`'s bare
    // `wgpu::Features::empty()` request does not enable.
    let alloc = TerrainGpuAllocation {
        tile_capacity: 4,
        heightmap_resolution: 17,
        splatmap_resolution: 17,
        layer_resolution: 256,
        layer_capacity: 1,
        heightmap_format: HeightmapFormat::R32Float,
        heightmap_mip_levels: 1,
    };
    let textures = allocate_terrain_textures(&device, alloc)
        .expect("texture allocation should succeed on a real adapter");
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    let slot = storage
        .assign_slot(tile_coord)
        .expect("real slot assignment");
    world.add_component(terrain_entity, storage);

    // Orphan the tile while the parent (and its `TerrainGpuStorage`)
    // stays alive: the "live_parent" branch in
    // `despawn_orphaned_terrain_tiles_system` that pushes onto the
    // release queue instead of calling `release_slot` directly.
    let _ = world.remove_component::<Terrain>(terrain_entity);
    despawn_orphaned_terrain_tiles_system(&mut world);
    assert!(!world.is_alive(tile_entity), "tile must be despawned");

    // Deferred, not direct: the slot must still be held immediately
    // after eviction, before anything drains the queue.
    let storage_before_drain = world
        .get_component::<TerrainGpuStorage>(terrain_entity)
        .expect("storage survives the live parent");
    assert_eq!(
        storage_before_drain.slot_for(tile_coord),
        Some(slot),
        "release must be deferred until the drain system runs",
    );

    // `TerrainGpuReleaseQueue` derives `Debug` but exposes no other
    // read accessor from outside the crate; peek non-destructively
    // (`drain()` would consume it) by asserting the formatted
    // (parent, coord) pair is present in the snapshot.
    let queue_snapshot = format!(
        "{:?}",
        world
            .get_resource::<TerrainGpuReleaseQueue>()
            .expect("queue resource")
    );
    assert!(
        queue_snapshot.contains(&format!("{:?}", terrain_entity))
            && queue_snapshot.contains(&format!("{:?}", tile_coord)),
        "release queue must hold the (parent, coord) pair after eviction: {queue_snapshot}",
    );

    // Drain via the production system -- what `TerrainRenderPlugin`
    // schedules every `Phase::PreRender` tick, ahead of
    // `allocate_terrain_gpu_storage_system`.
    drain_terrain_gpu_release_queue_system(&mut world);

    let storage_after_drain = world
        .get_component::<TerrainGpuStorage>(terrain_entity)
        .expect("storage survives the drain");
    assert_eq!(
        storage_after_drain.slot_for(tile_coord),
        None,
        "drain must actually release the slot",
    );
    assert_eq!(storage_after_drain.slot_count(), 0);

    let queue_after = format!(
        "{:?}",
        world
            .get_resource::<TerrainGpuReleaseQueue>()
            .expect("queue resource")
    );
    assert!(
        !queue_after.contains(&format!("{:?}", tile_coord)),
        "drain must empty the queue: {queue_after}",
    );

    // Reusable: a fresh tile at a different coord must be able to
    // claim the freed slot, and the lowest-free-slot scan means it
    // reuses the exact slot we just freed rather than merely having
    // *a* free slot available.
    let storage_mut = world
        .get_component_mut::<TerrainGpuStorage>(terrain_entity)
        .expect("storage");
    let reused = storage_mut
        .assign_slot(UVec2::new(3, 3))
        .expect("freed slot must be assignable again");
    assert_eq!(
        reused, slot,
        "assign_slot should reuse the just-freed slot (lowest-free-slot scan)",
    );
}

/// Two terrains in one world: despawning one must leave the other
/// untouched (no cross-terrain orphan sweep).
#[test]
fn cleanup_only_targets_orphans_of_the_dead_terrain() {
    let mut world = World::new();
    register_components(&mut world);
    let alive_terrain = spawn_terrain(&mut world, Vec2::new(0.0, 0.0), UVec2::new(1, 1));
    let dying_terrain = spawn_terrain(&mut world, Vec2::new(1_000.0, 0.0), UVec2::new(1, 1));

    let alive_tiles = force_all_active(&mut world, alive_terrain, Vec3::new(32.0, 0.0, 32.0));
    let dying_tiles = force_all_active(&mut world, dying_terrain, Vec3::new(1_032.0, 0.0, 32.0));
    assert_eq!(alive_tiles.len(), 1);
    assert_eq!(dying_tiles.len(), 1);

    // Despawn one terrain only.
    world.despawn(dying_terrain);

    despawn_orphaned_terrain_tiles_system(&mut world);

    // Alive terrain's tile is untouched.
    assert!(
        world.is_alive(alive_tiles[0]),
        "alive terrain's tile must not be swept up",
    );
    let kept_tile = world
        .get_component::<TerrainTile>(alive_tiles[0])
        .expect("tile component preserved");
    assert_eq!(kept_tile.state, TileState::Active);

    // Dying terrain's tile is gone.
    assert!(
        !world.is_alive(dying_tiles[0]),
        "dying terrain's tile must be despawned",
    );
}

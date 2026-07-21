use super::*;
use acacia_ecs::hierarchy::{Children, Parent};

#[test]
fn system_no_op_without_gpu() {
    let mut world = World::new();
    register_components(&mut world);
    upload_active_tiles_system(&mut world);
    // No GpuDevice, no panic, no upload.
    assert_eq!(0, count_tiles(&world));
}

fn register_components(world: &mut World) {
    world.register_component::<Terrain>("Terrain");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    world.register_component::<Children>("Children");
    world.register_component::<Parent>("Parent");
}

fn count_tiles(world: &World) -> usize {
    let tid = ComponentTypeId::of::<TerrainTile>();
    let mut count = 0;
    for table in world.archetypes().tables_iter() {
        if table.has_component(tid) {
            count += table.entities().len();
        }
    }
    count
}

fn rebuild_test_derived(tile: &mut crate::data::TerrainTileData) {
    crate::tile_loader::rebuild_derived_tile_data(
        tile,
        crate::data::HeightmapFormat::R32Float,
        (0.0, 10.0),
        64.0,
    )
    .unwrap();
}

// Confirms the upload job's `hole_bits` field is cloned from
// the tile data's `HoleMask::bits()` and matches the per-slot
// word count. This is the structural contract the apply pass
// depends on: if `build_upload_plan` were to skip the
// hole_bits clone, the apply pass would write zeros, silently
// dropping authored holes. The integration of
// `write_hole_mask_slot` itself is covered by the real-adapter
// tests in `gpu_storage::tests`.
#[test]
fn upload_job_clones_hole_bits_from_tile_data() {
    use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
    use crate::hole_mask::HoleMask;
    use acacia_core::AssetId;
    use acacia_loader::Handle;

    let resolution: u32 = 17;
    let mut hole_mask = HoleMask::new(resolution);
    hole_mask.set_hole(3, 5, true).unwrap();
    hole_mask.set_hole(15, 9, true).unwrap();
    let expected_bits = hole_mask.bits().to_vec();

    let mut world = World::new();
    register_components(&mut world);
    let terrain_data = TerrainData {
        grid_size: UVec2::new(1, 1),
        tile_world_size: 64.0,
        height_range: (0.0, 10.0),
        heightmap_resolution: resolution,
        heightmap_format: HeightmapFormat::R32Float,
        splatmap_resolution: resolution,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    };
    let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
    terrain_handle.set_loading();
    terrain_handle.set_loaded(terrain_data);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain {
            terrain_data: terrain_handle,
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            world_origin_xz: glam::Vec2::ZERO,
            streaming_config: crate::components::StreamingConfig::default(),
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        },
    );
    // Storage with a fake textures allocation just so the
    // plan's `assign_slot` returns a slot rather than bailing.
    let mut storage = TerrainGpuStorage::new();
    let alloc = crate::upload::TerrainGpuAllocation {
        tile_capacity: 4,
        heightmap_resolution: resolution,
        splatmap_resolution: resolution,
        layer_resolution: 64,
        layer_capacity: 4,
        heightmap_format: HeightmapFormat::R32Float,
        heightmap_mip_levels: 1,
    };
    // Inject a fake textures via the same path the alloc system
    // uses, but skip the real wgpu allocation when no adapter
    // is available — we only need the cached
    // `hole_mask_words_per_slot` for the plan walk.
    // The plan uses `storage.is_allocated()` so we have to
    // pass through a real allocation. Skip when no adapter.
    let Some((device, _queue)) = try_device_with_queue() else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };
    let textures = crate::upload::allocate_terrain_textures(&device, alloc).unwrap();
    storage.replace_with(textures, alloc);
    world.add_component(terrain_entity, storage);

    let mut tile_data = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: vec![0u8; (resolution * resolution * 4) as usize],
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask,
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    };
    rebuild_test_derived(&mut tile_data);
    let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
    tile_handle.set_loading();
    tile_handle.set_loaded(tile_data);
    let tile_entity = world.spawn();
    world.add_component(
        tile_entity,
        TerrainTile {
            state: TileState::Active,
            coord: UVec2::ZERO,
            tile_data: Some(tile_handle),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile_entity, Parent(terrain_entity));

    let plan = build_upload_plan(&mut world);
    assert_eq!(plan.uploads.len(), 1, "single active tile -> one job");
    let job = &plan.uploads[0];
    assert_eq!(
        job.hole_bits, expected_bits,
        "hole_bits payload must match HoleMask::bits() verbatim",
    );
    assert_eq!(
        job.hole_bits.len(),
        HoleMask::word_count(resolution),
        "word count must match the heightmap resolution",
    );
}

#[test]
fn planning_reserves_distinct_slot_when_existing_coord_is_above_64() {
    use crate::components::StreamingConfig;
    use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
    use crate::hole_mask::HoleMask;
    use acacia_core::AssetId;
    use acacia_loader::Handle;

    let Some((device, _queue)) = try_device_with_queue() else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };
    let resolution: u32 = 17;
    let mut world = World::new();
    register_components(&mut world);

    let terrain_data = TerrainData {
        grid_size: UVec2::new(128, 1),
        tile_world_size: 64.0,
        height_range: (0.0, 10.0),
        heightmap_resolution: resolution,
        heightmap_format: HeightmapFormat::R32Float,
        splatmap_resolution: resolution,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    };
    let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
    terrain_handle.set_loading();
    terrain_handle.set_loaded(terrain_data);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain {
            terrain_data: terrain_handle,
            grid_size: UVec2::new(128, 1),
            tile_world_size: 64.0,
            world_origin_xz: glam::Vec2::ZERO,
            streaming_config: StreamingConfig::default(),
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        },
    );

    let alloc = crate::upload::TerrainGpuAllocation {
        tile_capacity: 4,
        heightmap_resolution: resolution,
        splatmap_resolution: resolution,
        layer_resolution: 64,
        layer_capacity: 4,
        heightmap_format: HeightmapFormat::R32Float,
        heightmap_mip_levels: 1,
    };
    let textures = crate::upload::allocate_terrain_textures(&device, alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    let occupied_slot = storage.assign_slot(UVec2::new(100, 0)).unwrap();
    world.add_component(terrain_entity, storage);

    let pixels = (resolution * resolution) as usize;
    let mut tile_data = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: vec![0u8; pixels * 4],
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    };
    rebuild_test_derived(&mut tile_data);
    let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
    tile_handle.set_loading();
    tile_handle.set_loaded(tile_data);
    let tile_entity = world.spawn();
    world.add_component(
        tile_entity,
        TerrainTile {
            state: TileState::Active,
            coord: UVec2::ZERO,
            tile_data: Some(tile_handle),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile_entity, Parent(terrain_entity));

    let plan = build_upload_plan(&mut world);
    assert_eq!(plan.uploads.len(), 1);
    assert_ne!(
        plan.uploads[0].slot, occupied_slot,
        "new upload must not overwrite an existing high-coordinate tile slot",
    );
    let storage = world
        .get_component::<TerrainGpuStorage>(terrain_entity)
        .unwrap();
    assert_eq!(storage.slot_for(UVec2::new(100, 0)), Some(occupied_slot));
    assert_eq!(storage.slot_for(UVec2::ZERO), Some(plan.uploads[0].slot));
}

#[test]
fn failed_new_slot_upload_keeps_dirty_region_and_releases_slot() {
    use crate::components::StreamingConfig;
    use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
    use crate::hole_mask::HoleMask;
    use acacia_core::AssetId;
    use acacia_loader::Handle;

    let Ok(gpu) = GpuDevice::new(None) else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };
    let resolution: u32 = 17;
    let mut world = World::new();
    register_components(&mut world);

    let terrain_data = TerrainData {
        grid_size: UVec2::new(1, 1),
        tile_world_size: 64.0,
        height_range: (0.0, 10.0),
        heightmap_resolution: resolution,
        heightmap_format: HeightmapFormat::R32Float,
        splatmap_resolution: resolution,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    };
    let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
    terrain_handle.set_loading();
    terrain_handle.set_loaded(terrain_data);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain {
            terrain_data: terrain_handle,
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            world_origin_xz: glam::Vec2::ZERO,
            streaming_config: StreamingConfig::default(),
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        },
    );

    let alloc = crate::upload::TerrainGpuAllocation {
        tile_capacity: 4,
        heightmap_resolution: resolution,
        splatmap_resolution: resolution,
        layer_resolution: 64,
        layer_capacity: 4,
        heightmap_format: HeightmapFormat::R32Float,
        heightmap_mip_levels: 1,
    };
    let textures = crate::upload::allocate_terrain_textures(gpu.device(), alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    world.add_component(terrain_entity, storage);

    let tile_data = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: vec![0u8; 4],
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    };
    let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
    tile_handle.set_loading();
    tile_handle.set_loaded(tile_data);
    let tile_entity = world.spawn();
    world.add_component(
        tile_entity,
        TerrainTile {
            state: TileState::Active,
            coord: UVec2::ZERO,
            tile_data: Some(tile_handle),
            dirty_region: Some(TexelRect::full(resolution)),
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile_entity, Parent(terrain_entity));
    world.insert_resource(gpu);

    upload_active_tiles_system(&mut world);

    let storage = world
        .get_component::<TerrainGpuStorage>(terrain_entity)
        .unwrap();
    assert_eq!(
        storage.slot_for(UVec2::ZERO),
        None,
        "failed first upload must not expose a slot to render",
    );
    let tile = world.get_component::<TerrainTile>(tile_entity).unwrap();
    assert_eq!(tile.dirty_region, Some(TexelRect::full(resolution)));
    assert!(!tile.pending_collider_rebuild);
}

/// End-to-end integration: rebuild a dirty tile's strict-v1 derived
/// payloads, publish them back to its handle, upload the normal map,
/// and expose the slot to rendering.
#[test]
fn upload_rebuilds_and_marks_required_normal_map() {
    use crate::components::StreamingConfig;
    use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
    use crate::hole_mask::HoleMask;
    use acacia_core::AssetId;
    use acacia_gpu::GpuDevice;
    use acacia_loader::Handle;

    let Some(gpu_device) = GpuDevice::new(None).ok() else {
        eprintln!("skipping: no GpuDevice (no adapter)");
        return;
    };
    let device = gpu_device.device().clone();
    let resolution: u32 = 17;

    let mut world = World::new();
    register_components(&mut world);
    world.insert_resource(gpu_device);

    let terrain_data = TerrainData {
        grid_size: UVec2::new(1, 1),
        tile_world_size: 64.0,
        height_range: (0.0, 10.0),
        heightmap_resolution: resolution,
        heightmap_format: HeightmapFormat::R32Float,
        splatmap_resolution: resolution,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    };
    let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
    terrain_handle.set_loading();
    terrain_handle.set_loaded(terrain_data);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain {
            terrain_data: terrain_handle,
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            world_origin_xz: glam::Vec2::ZERO,
            streaming_config: StreamingConfig::default(),
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        },
    );

    let alloc = crate::upload::TerrainGpuAllocation {
        tile_capacity: 4,
        heightmap_resolution: resolution,
        splatmap_resolution: resolution,
        layer_resolution: 64,
        layer_capacity: 4,
        heightmap_format: HeightmapFormat::R32Float,
        heightmap_mip_levels: 1,
    };
    let textures = crate::upload::allocate_terrain_textures(&device, alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    world.add_component(terrain_entity, storage);

    // Start with authoring data whose heightmap changed while its
    // derived payloads are empty. The dirty upload must rebuild and
    // publish those payloads before exposing the slot.
    let pixels = (resolution * resolution) as usize;
    let tile_data = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: vec![0u8; pixels * 4], // R32Float
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    };
    let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
    tile_handle.set_loading();
    tile_handle.set_loaded(tile_data);
    let tile_entity = world.spawn();
    world.add_component(
        tile_entity,
        TerrainTile {
            state: TileState::Active,
            coord: UVec2::ZERO,
            tile_data: Some(tile_handle),
            dirty_region: Some(TexelRect::full(resolution)),
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile_entity, Parent(terrain_entity));

    // Pre-condition: storage has no normal maps yet.
    assert!(!world
        .get_component::<TerrainGpuStorage>(terrain_entity)
        .unwrap()
        .has_any_normal_map());

    upload_active_tiles_system(&mut world);

    // Post-condition: the slot now reports a normal map, which
    // the render feature reads to set `use_precomputed_normals`.
    let storage = world
        .get_component::<TerrainGpuStorage>(terrain_entity)
        .unwrap();
    assert!(
        storage.has_any_normal_map(),
        "uploading a strict-v1 tile must flip the normal-map flag",
    );
    let slot = storage.slot_for(UVec2::ZERO).unwrap();
    assert!(storage.has_normal_map_for_slot(slot));
    let tile = world.get_component::<TerrainTile>(tile_entity).unwrap();
    let refreshed = tile.tile_data.as_ref().unwrap().get().unwrap();
    assert_eq!(refreshed.heightmap_mips.len(), 4);
    assert_eq!(refreshed.normal_map.len(), pixels * 4);
}

/// A malformed programmatic tile without the required normal map
/// must not expose its newly-reserved slot to rendering.
#[test]
fn upload_rejects_tile_without_required_normal_map() {
    use crate::components::StreamingConfig;
    use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
    use crate::hole_mask::HoleMask;
    use acacia_core::AssetId;
    use acacia_gpu::GpuDevice;
    use acacia_loader::Handle;

    let Some(gpu_device) = GpuDevice::new(None).ok() else {
        eprintln!("skipping: no GpuDevice (no adapter)");
        return;
    };
    let device = gpu_device.device().clone();
    let resolution: u32 = 17;

    let mut world = World::new();
    register_components(&mut world);
    world.insert_resource(gpu_device);

    let terrain_data = TerrainData {
        grid_size: UVec2::new(1, 1),
        tile_world_size: 64.0,
        height_range: (0.0, 10.0),
        heightmap_resolution: resolution,
        heightmap_format: HeightmapFormat::R32Float,
        splatmap_resolution: resolution,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    };
    let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
    terrain_handle.set_loading();
    terrain_handle.set_loaded(terrain_data);
    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain {
            terrain_data: terrain_handle,
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            world_origin_xz: glam::Vec2::ZERO,
            streaming_config: StreamingConfig::default(),
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        },
    );
    let alloc = crate::upload::TerrainGpuAllocation {
        tile_capacity: 4,
        heightmap_resolution: resolution,
        splatmap_resolution: resolution,
        layer_resolution: 64,
        layer_capacity: 4,
        heightmap_format: HeightmapFormat::R32Float,
        heightmap_mip_levels: 1,
    };
    let textures = crate::upload::allocate_terrain_textures(&device, alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    world.add_component(terrain_entity, storage);

    let pixels = (resolution * resolution) as usize;
    let mut tile_data = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: vec![0u8; pixels * 4],
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    };
    rebuild_test_derived(&mut tile_data);
    tile_data.normal_map.clear();
    let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
    tile_handle.set_loading();
    tile_handle.set_loaded(tile_data);
    let tile_entity = world.spawn();
    world.add_component(
        tile_entity,
        TerrainTile {
            state: TileState::Active,
            coord: UVec2::ZERO,
            tile_data: Some(tile_handle),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile_entity, Parent(terrain_entity));

    upload_active_tiles_system(&mut world);

    let storage = world
        .get_component::<TerrainGpuStorage>(terrain_entity)
        .unwrap();
    assert_eq!(
        storage.slot_for(UVec2::ZERO),
        None,
        "a failed required-normal upload must release its new slot",
    );
    assert!(!storage.has_any_normal_map());
}

fn try_device_with_queue() -> Option<(wgpu::Device, wgpu::Queue)> {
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
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("acacia.terrain.upload_system.test.device"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        ..Default::default()
    }))
    .ok()?;
    Some((device, queue))
}

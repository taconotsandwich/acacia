use super::*;
use crate::data::TerrainData;
use acacia_core::HeightmapFormat;

fn dummy_alloc(format: HeightmapFormat) -> TerrainGpuAllocation {
    TerrainGpuAllocation {
        tile_capacity: 4,
        heightmap_resolution: 17,
        splatmap_resolution: 17,
        layer_resolution: 256,
        layer_capacity: 4,
        heightmap_format: format,
        heightmap_mip_levels: 1,
    }
}

#[test]
fn new_storage_has_no_backend_resources_or_slots() {
    let storage = TerrainGpuStorage::new();
    assert!(!storage.is_allocated());
    assert!(storage.textures().is_none());
    assert_eq!(storage.slot_count(), 0);
    assert!(storage.slot_for(UVec2::ZERO).is_none());
}

#[test]
fn slot_operations_before_allocation_are_safe() {
    let mut storage = TerrainGpuStorage::new();
    assert_eq!(storage.assign_slot(UVec2::ZERO).unwrap_err(), SlotError::NotAllocated);
    assert_eq!(storage.release_slot(UVec2::ZERO), None);
}

#[test]
fn matches_allocation_detects_stale_parameters() {
    let mut storage = TerrainGpuStorage::new();
    let original = dummy_alloc(HeightmapFormat::R16Unorm);
    storage.last_alloc = Some(original);
    assert!(storage.matches_allocation(&original));
    let differing = TerrainGpuAllocation {
        heightmap_format: HeightmapFormat::R32Float,
        ..original
    };
    assert!(!storage.matches_allocation(&differing));
    assert!(!TerrainGpuStorage::new().matches_allocation(&original));
}

#[test]
fn allocation_system_no_op_without_gpu() {
    let mut world = World::new();
    world.register_component::<Terrain3D>("Terrain3D");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    let entity = world.spawn();
    world.add_component(entity, dummy_terrain());
    allocate_terrain_gpu_storage_system(&mut world);
    assert!(world.get_component::<TerrainGpuStorage>(entity).is_none());
}

#[test]
fn normal_map_markers_are_tracked_without_backend_objects() {
    let mut storage = TerrainGpuStorage::new();
    assert!(!storage.has_any_normal_map());
    storage.mark_normal_map_uploaded(3);
    assert!(storage.has_any_normal_map());
    assert!(storage.has_normal_map_for_slot(3));
    assert!(!storage.has_normal_map_for_slot(0));
}

#[test]
fn layer_upload_cache_is_keyed_by_slot_and_channel() {
    let mut storage = TerrainGpuStorage::new();
    let asset = acacia_core::AssetId::new().value();
    storage.mark_layer_texture_uploaded(2, 1, asset);
    assert_eq!(storage.uploaded_layer_texture(2, 1), Some(asset));
    assert_eq!(storage.uploaded_layer_texture(2, 0), None);
    assert_eq!(storage.uploaded_layer_texture(1, 1), None);
}

#[test]
fn pack_slot_map_entry_encodes_slot_and_mip_without_colliding_with_unloaded() {
    assert_eq!(pack_slot_map_entry(0, 0), 0);
    let packed = pack_slot_map_entry(5, 2);
    assert_ne!(packed, SLOT_MAP_UNLOADED);
    assert_eq!(packed & SLOT_MAP_SLOT_MASK, 5);
    assert_eq!(packed >> SLOT_MAP_MIP_SHIFT, 2);

    let max_valid = pack_slot_map_entry(SLOT_MAP_SLOT_MASK, 13);
    assert_ne!(max_valid, SLOT_MAP_UNLOADED);
    assert_eq!(max_valid & SLOT_MAP_SLOT_MASK, SLOT_MAP_SLOT_MASK);
    assert_eq!(max_valid >> SLOT_MAP_MIP_SHIFT, 13);
}

fn dummy_terrain() -> Terrain3D {
    use acacia_core::AssetId;
    use acacia_loader::Handle;

    let data = TerrainData {
        grid_size: UVec2::new(2, 2),
        tile_world_size: 256.0,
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
        tiles: std::collections::BTreeMap::new(),
        tile_path_prefix: String::new(),
    };
    let handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, data);
    Terrain3D {
        terrain_data: handle,
        grid_size: UVec2::new(2, 2),
        tile_world_size: 256.0,
        world_origin_xz: glam::Vec2::ZERO,
        streaming_config: crate::components::StreamingConfig::default(),
        clipmap_levels: 6,
        clipmap_base_resolution: 64,
        collision_resolution: 0,
    }
}

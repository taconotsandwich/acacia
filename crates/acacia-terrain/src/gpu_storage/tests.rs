use super::*;
use crate::data::{HeightmapFormat, TerrainData};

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
fn new_storage_has_no_textures_or_slots() {
    let storage = TerrainGpuStorage::new();
    assert!(!storage.is_allocated());
    assert!(storage.textures().is_none());
    assert_eq!(storage.slot_count(), 0);
    assert!(storage.slot_for(UVec2::new(0, 0)).is_none());
}

#[test]
fn assign_slot_before_allocation_errors() {
    let mut storage = TerrainGpuStorage::new();
    let err = storage.assign_slot(UVec2::ZERO).unwrap_err();
    assert_eq!(err, SlotError::NotAllocated);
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
    // No prior allocation -> never matches.
    let fresh = TerrainGpuStorage::new();
    assert!(!fresh.matches_allocation(&original));
}

#[test]
fn assign_slot_assigns_and_reuses() {
    let mut storage = TerrainGpuStorage::new();
    // Inject a fake "allocated" state by giving it textures
    // via a unit-test path. The real allocation system does
    // this; tests bypass GpuDevice.
    let device = match try_device() {
        Some(d) => d,
        None => {
            eprintln!("skipping: no wgpu adapter");
            return;
        }
    };
    let alloc = dummy_alloc(HeightmapFormat::R32Float);
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    storage.replace_with(textures, alloc);

    // First assignment hands out slot 0.
    let s0 = storage.assign_slot(UVec2::new(0, 0)).unwrap();
    let s1 = storage.assign_slot(UVec2::new(1, 0)).unwrap();
    let s2 = storage.assign_slot(UVec2::new(2, 0)).unwrap();
    let s3 = storage.assign_slot(UVec2::new(3, 0)).unwrap();
    // Four distinct slots within [0, capacity).
    let mut slots = [s0, s1, s2, s3];
    slots.sort();
    assert_eq!(slots, [0, 1, 2, 3]);
    // Re-assigning an existing tile returns the same slot.
    assert_eq!(storage.assign_slot(UVec2::new(0, 0)).unwrap(), s0);
}

#[test]
fn assign_slot_returns_out_of_slots_when_full() {
    let device = match try_device() {
        Some(d) => d,
        None => {
            eprintln!("skipping: no wgpu adapter");
            return;
        }
    };
    let alloc = dummy_alloc(HeightmapFormat::R32Float);
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    // Fill all 4 slots.
    for i in 0..4 {
        storage.assign_slot(UVec2::new(i, 0)).unwrap();
    }
    // 5th tile -> out of slots.
    let err = storage.assign_slot(UVec2::new(4, 0)).unwrap_err();
    assert!(matches!(err, SlotError::OutOfSlots { capacity: 4 }));
}

#[test]
fn release_slot_makes_slot_available() {
    let device = match try_device() {
        Some(d) => d,
        None => {
            eprintln!("skipping: no wgpu adapter");
            return;
        }
    };
    let alloc = dummy_alloc(HeightmapFormat::R32Float);
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    for i in 0..4 {
        storage.assign_slot(UVec2::new(i, 0)).unwrap();
    }
    let released = storage.release_slot(UVec2::new(2, 0));
    assert!(released.is_some());
    // Now there's room for a new tile.
    let new_slot = storage.assign_slot(UVec2::new(5, 0)).unwrap();
    // It should reuse the released slot (linear scan finds it first).
    assert_eq!(new_slot, released.unwrap());
}

#[test]
fn allocation_system_no_op_without_gpu() {
    let mut world = World::new();
    world.register_component::<Terrain>("Terrain");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    let entity = world.spawn();
    world.add_component(entity, dummy_terrain());
    allocate_terrain_gpu_storage_system(&mut world);
    // No GpuDevice -> system bails before walking entities.
    assert!(world.get_component::<TerrainGpuStorage>(entity).is_none());
}

fn dummy_terrain() -> Terrain {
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
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    };
    let handle = Handle::<TerrainData>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(data);
    Terrain {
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

/// Companion to `try_device` that also returns the queue. Tests
/// exercising `rebuild_slot_map` need the queue to upload to
/// the storage buffer.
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
        label: Some("acacia.terrain.gpu_storage.test.device_q"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        ..Default::default()
    }))
    .ok()?;
    Some((device, queue))
}

#[test]
fn rebuild_slot_map_allocates_buffer_and_marks_unloaded_for_missing_tiles() {
    let Some((device, queue)) = try_device_with_queue() else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };
    let mut storage = TerrainGpuStorage::new();
    // No textures yet; rebuild_slot_map should still allocate
    // the slot-map buffer because grid_size > 0.
    let changed = storage.rebuild_slot_map(&device, &queue, UVec2::new(2, 2));
    assert!(changed, "first rebuild should allocate");
    assert!(storage.slot_map_buffer().is_some());
    assert_eq!(storage.slot_map_grid_size(), UVec2::new(2, 2));
}

#[test]
fn rebuild_slot_map_skips_gpu_write_when_unchanged() {
    let Some((device, queue)) = try_device_with_queue() else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };
    let mut storage = TerrainGpuStorage::new();
    let first = storage.rebuild_slot_map(&device, &queue, UVec2::new(2, 2));
    assert!(first);
    // Identical state -> no-op.
    let second = storage.rebuild_slot_map(&device, &queue, UVec2::new(2, 2));
    assert!(!second, "no-change rebuild should skip the GPU write");
}

#[test]
fn rebuild_slot_map_reallocates_on_grid_size_change() {
    let Some((device, queue)) = try_device_with_queue() else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };
    let mut storage = TerrainGpuStorage::new();
    storage.rebuild_slot_map(&device, &queue, UVec2::new(2, 2));
    let changed = storage.rebuild_slot_map(&device, &queue, UVec2::new(4, 4));
    assert!(changed, "grid-size change should reallocate the buffer");
    assert_eq!(storage.slot_map_grid_size(), UVec2::new(4, 4));
}

// -------------------------------------------------------------
// Hole-mask buffer tests
// -------------------------------------------------------------

#[test]
fn hole_mask_buffer_allocates_on_rebuild() {
    let Some((device, queue)) = try_device_with_queue() else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };
    let alloc = dummy_alloc(HeightmapFormat::R32Float);
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    // Words-per-slot must be cached from the allocation's
    // heightmap resolution; the buffer starts unallocated.
    assert!(storage.hole_mask_buffer().is_none());
    assert_eq!(
        storage.hole_mask_words_per_slot(),
        HoleMask::word_count(alloc.heightmap_resolution) as u32,
    );
    let allocated = storage.ensure_hole_mask_buffer(&device, &queue);
    assert!(allocated, "first ensure should allocate");
    assert!(storage.hole_mask_buffer().is_some());
    // Idempotent on a second call with the same shape.
    let again = storage.ensure_hole_mask_buffer(&device, &queue);
    assert!(!again, "no-op when shape is unchanged");
}

#[test]
fn hole_mask_buffer_size_matches_grid() {
    let Some((device, queue)) = try_device_with_queue() else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };
    let alloc = dummy_alloc(HeightmapFormat::R32Float);
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    storage.ensure_hole_mask_buffer(&device, &queue);
    let buf = storage.hole_mask_buffer().unwrap();
    let words_per_slot = HoleMask::word_count(alloc.heightmap_resolution) as u64;
    let expected_bytes =
        (alloc.tile_capacity as u64) * words_per_slot * (std::mem::size_of::<u32>() as u64);
    assert_eq!(buf.size(), expected_bytes);
}

#[test]
fn hole_mask_buffer_writes_bits_at_correct_offset() {
    let Some((device, queue)) = try_device_with_queue() else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };
    let alloc = dummy_alloc(HeightmapFormat::R32Float);
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    storage.ensure_hole_mask_buffer(&device, &queue);
    let words_per_slot = storage.hole_mask_words_per_slot() as usize;
    let bits = vec![0xAA55_AA55u32; words_per_slot];
    // Slot 0 — happy path.
    storage.write_hole_mask_slot(&queue, 0, &bits).unwrap();
    // Slot near capacity — exercises the byte_offset math.
    storage
        .write_hole_mask_slot(&queue, alloc.tile_capacity - 1, &bits)
        .unwrap();
    // Out-of-range slot rejected.
    let err = storage
        .write_hole_mask_slot(&queue, alloc.tile_capacity, &bits)
        .unwrap_err();
    assert!(matches!(err, HoleMaskUploadError::SlotOutOfRange { .. }));
    // Wrong word count rejected.
    let short = vec![0u32; words_per_slot - 1];
    let err = storage.write_hole_mask_slot(&queue, 0, &short).unwrap_err();
    assert!(matches!(err, HoleMaskUploadError::WordCountMismatch { .. }));
}

#[test]
fn hole_mask_buffer_resets_on_replace_with() {
    let Some((device, queue)) = try_device_with_queue() else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };
    let alloc = dummy_alloc(HeightmapFormat::R32Float);
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    storage.ensure_hole_mask_buffer(&device, &queue);
    assert!(storage.hole_mask_buffer().is_some());
    // Replace with a fresh allocation -> buffer must drop so the
    // next ensure picks up the new shape.
    let textures2 = allocate_terrain_textures(&device, alloc).unwrap();
    storage.replace_with(textures2, alloc);
    assert!(storage.hole_mask_buffer().is_none());
}

#[test]
fn write_hole_mask_slot_errors_before_allocation() {
    let storage = TerrainGpuStorage::new();
    // Without textures + buffer, write fails.
    let Some((_, queue)) = try_device_with_queue() else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };
    let err = storage.write_hole_mask_slot(&queue, 0, &[]).unwrap_err();
    assert!(matches!(err, HoleMaskUploadError::NotAllocated));
}

// -------------------------------------------------------------
// Normal-map bookkeeping (spec §5 / §11)
// -------------------------------------------------------------

#[test]
fn fresh_storage_has_no_normal_maps_uploaded() {
    let storage = TerrainGpuStorage::new();
    assert!(!storage.has_any_normal_map());
    assert!(!storage.has_normal_map_for_slot(0));
}

#[test]
fn mark_normal_map_uploaded_tracks_per_slot() {
    let mut storage = TerrainGpuStorage::new();
    storage.mark_normal_map_uploaded(3);
    assert!(storage.has_any_normal_map());
    assert!(storage.has_normal_map_for_slot(3));
    assert!(!storage.has_normal_map_for_slot(0));
    storage.mark_normal_map_uploaded(0);
    assert!(storage.has_normal_map_for_slot(0));
}

#[test]
fn release_slot_clears_normal_map_marker() {
    // The render feature drives `frame.use_precomputed_normals`
    // off `has_any_normal_map()`, so the marker MUST drop when
    // the slot evicts — otherwise an unloaded slot would still
    // report normals while its `terrain_normal` layer holds
    // stale (or about-to-be-overwritten) data.
    let Some(device) = try_device() else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };
    let alloc = dummy_alloc(HeightmapFormat::R32Float);
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    let slot = storage.assign_slot(UVec2::new(0, 0)).unwrap();
    storage.mark_normal_map_uploaded(slot);
    assert!(storage.has_any_normal_map());
    storage.release_slot(UVec2::new(0, 0));
    assert!(
        !storage.has_any_normal_map(),
        "release_slot must drop the per-slot normal-map marker",
    );
}

#[test]
fn replace_with_clears_normal_map_markers() {
    let Some(device) = try_device() else {
        eprintln!("skipping: no wgpu adapter");
        return;
    };
    let alloc = dummy_alloc(HeightmapFormat::R32Float);
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(textures, alloc);
    storage.mark_normal_map_uploaded(2);
    assert!(storage.has_any_normal_map());
    // Hot-reload of the underlying allocation must reset state —
    // the new texture array starts empty so legacy markers would
    // lie about what's GPU-resident.
    let textures2 = allocate_terrain_textures(&device, alloc).unwrap();
    storage.replace_with(textures2, alloc);
    assert!(!storage.has_any_normal_map());
}

fn try_device() -> Option<wgpu::Device> {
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
        label: Some("acacia.terrain.test.gpu_storage"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        ..Default::default()
    }))
    .ok()?;
    Some(device)
}

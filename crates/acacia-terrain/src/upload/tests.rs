use super::*;

fn try_device() -> Option<(wgpu::Device, wgpu::Queue)> {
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
    // R16Unorm textures require TEXTURE_FORMAT_16BIT_NORM. Opt in
    // when available so the R16Unorm allocate/upload tests can
    // exercise the spec's preferred heightmap format; otherwise the
    // device is restricted to R32Float and a R16Unorm allocation
    // would fail with the same error real games would see.
    let adapter_features = adapter.features();
    let mut required = wgpu::Features::empty();
    if adapter_features.contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM) {
        required |= wgpu::Features::TEXTURE_FORMAT_16BIT_NORM;
    }
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("acacia.terrain.upload.test.device"),
        required_features: required,
        required_limits: wgpu::Limits::default(),
        ..Default::default()
    }))
    .ok()?;
    Some((device, queue))
}

fn default_alloc_with_format(format: HeightmapFormat) -> TerrainGpuAllocation {
    TerrainGpuAllocation {
        tile_capacity: 4,
        heightmap_resolution: 33,
        splatmap_resolution: 33,
        layer_resolution: 64,
        layer_capacity: 4,
        heightmap_format: format,
        // Single mip is the legacy default; mip-aware tests pass
        // their own allocation with a larger value.
        heightmap_mip_levels: 1,
    }
}

/// Adapter-aware allocator: pick R16Unorm when the device opted
/// into TEXTURE_FORMAT_16BIT_NORM, otherwise fall back to R32Float.
/// Mirrors what production code should do.
fn default_alloc_for(device: &wgpu::Device) -> TerrainGpuAllocation {
    let fmt = if device
        .features()
        .contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
    {
        HeightmapFormat::R16Unorm
    } else {
        HeightmapFormat::R32Float
    };
    default_alloc_with_format(fmt)
}

// -----------------------------------------------------------------
// Real-adapter tests
// -----------------------------------------------------------------

#[test]
fn allocate_succeeds_on_real_adapter() {
    let Some((device, _queue)) = try_device() else {
        eprintln!("skipping terrain upload allocate test: no adapter available");
        return;
    };
    let result = allocate_terrain_textures(&device, default_alloc_for(&device));
    assert!(result.is_ok(), "alloc failed: {result:?}");
}

#[test]
fn allocate_rejects_zero_capacity_without_adapter_call() {
    let Some((device, _queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let mut alloc = default_alloc_for(&device);
    alloc.tile_capacity = 0;
    let err = allocate_terrain_textures(&device, alloc).unwrap_err();
    assert!(matches!(err, UploadError::ZeroCapacity));
}

#[test]
fn upload_heightmap_round_trip_on_real_adapter() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let alloc = default_alloc_for(&device);
    let bpt = alloc.heightmap_format.bytes_per_texel();
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let bytes = vec![0x42u8; (33 * 33) as usize * bpt];
    let result = upload_tile_heightmap(&queue, &textures, 0, &bytes);
    assert!(result.is_ok(), "upload failed: {result:?}");
}

#[test]
fn upload_rejects_wrong_size() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
    let bytes = vec![0u8; 7]; // bogus length
    let err = upload_tile_heightmap(&queue, &textures, 0, &bytes).unwrap_err();
    assert!(matches!(
        err,
        UploadError::ByteCountMismatch {
            label: "heightmap",
            ..
        }
    ));
}

#[test]
fn upload_rejects_out_of_range_slot() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let alloc = default_alloc_for(&device);
    let bpt = alloc.heightmap_format.bytes_per_texel();
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let bytes = vec![0u8; (33 * 33) as usize * bpt];
    let err = upload_tile_heightmap(&queue, &textures, 99, &bytes).unwrap_err();
    assert!(matches!(err, UploadError::SlotOutOfRange { slot: 99, .. }));
}

#[test]
fn upload_splatmap_round_trip_on_real_adapter() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
    let bytes = vec![0xccu8; (33 * 33 * 4) as usize];
    let result = upload_tile_splatmap_chunk(&queue, &textures, 1, 0, &bytes);
    assert!(result.is_ok(), "upload failed: {result:?}");
}

#[test]
fn upload_heightmap_rect_at_corner_on_real_adapter() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let alloc = default_alloc_for(&device);
    let bpt = alloc.heightmap_format.bytes_per_texel();
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let bytes = vec![0x42u8; (33 * 33) as usize * bpt];
    // 4x4 rect at (5, 7).
    let rect = TexelRect::new(5, 7, 4, 4);
    let result = upload_tile_heightmap_rect(&queue, &textures, 0, rect, &bytes);
    assert!(result.is_ok(), "rect upload failed: {result:?}");
}

#[test]
fn upload_heightmap_rect_full_tile_matches_full_upload() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let alloc = default_alloc_for(&device);
    let bpt = alloc.heightmap_format.bytes_per_texel();
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let bytes = vec![0x42u8; (33 * 33) as usize * bpt];
    // Full-tile rect = same upload extent as the full path.
    let rect = TexelRect::full(33);
    assert!(upload_tile_heightmap_rect(&queue, &textures, 0, rect, &bytes).is_ok());
}

#[test]
fn upload_heightmap_rect_empty_short_circuits_ok() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let alloc = default_alloc_for(&device);
    let bpt = alloc.heightmap_format.bytes_per_texel();
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let bytes = vec![0u8; (33 * 33) as usize * bpt];
    // Empty rect -> no GPU work.
    assert!(upload_tile_heightmap_rect(&queue, &textures, 0, TexelRect::EMPTY, &bytes).is_ok());
    // Rect entirely outside resolution -> clips to empty -> ok.
    let oob = TexelRect::new(100, 100, 5, 5);
    assert!(upload_tile_heightmap_rect(&queue, &textures, 0, oob, &bytes).is_ok());
}

#[test]
fn upload_heightmap_rect_rejects_out_of_range_slot() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let alloc = default_alloc_for(&device);
    let bpt = alloc.heightmap_format.bytes_per_texel();
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let bytes = vec![0u8; (33 * 33) as usize * bpt];
    let rect = TexelRect::new(0, 0, 4, 4);
    let err = upload_tile_heightmap_rect(&queue, &textures, 99, rect, &bytes).unwrap_err();
    assert!(matches!(err, UploadError::SlotOutOfRange { slot: 99, .. }));
}

#[test]
fn upload_heightmap_rect_rejects_wrong_full_byte_count() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
    // Pass a heightmap shorter than the full tile would need.
    let bytes = vec![0u8; 7];
    let rect = TexelRect::new(0, 0, 4, 4);
    let err = upload_tile_heightmap_rect(&queue, &textures, 0, rect, &bytes).unwrap_err();
    assert!(matches!(
        err,
        UploadError::ByteCountMismatch {
            label: "heightmap",
            ..
        }
    ));
}

#[test]
fn upload_splatmap_rect_round_trip_on_real_adapter() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
    let bytes = vec![0xccu8; (33 * 33 * 4) as usize];
    let rect = TexelRect::new(1, 2, 8, 6);
    let result = upload_tile_splatmap_chunk_rect(&queue, &textures, 1, 0, rect, &bytes);
    assert!(result.is_ok(), "splatmap rect upload failed: {result:?}");
}

#[test]
fn pack_rect_rows_extracts_contiguous_payload() {
    // 4x4 source, 1 byte per texel. Identifiable pattern so we
    // can verify the extracted rect is row-major and correctly
    // offset.
    let src: Vec<u8> = (0..16).collect();
    // Rect (1, 1, 2, 2) -> texels at (1,1), (2,1), (1,2), (2,2)
    // = src[5], src[6], src[9], src[10] = 5, 6, 9, 10.
    let rect = TexelRect::new(1, 1, 2, 2);
    let packed = pack_rect_rows(&src, 4, 1, rect);
    assert_eq!(packed, vec![5, 6, 9, 10]);
}

#[test]
fn splatmap_layer_index_packs_chunks_per_tile() {
    // Tile 0: layers 0, 1, 2, 3.
    assert_eq!(splatmap_layer_index(0, 0), 0);
    assert_eq!(splatmap_layer_index(0, 3), 3);
    // Tile 1: layers 4, 5, 6, 7.
    assert_eq!(splatmap_layer_index(1, 0), 4);
    assert_eq!(splatmap_layer_index(1, 3), 7);
    // Tile 5: layers 20, 21, 22, 23.
    assert_eq!(splatmap_layer_index(5, 2), 22);
}

#[test]
fn splatmap_chunks_per_tile_matches_spec_maximum() {
    // Spec §3 caps splatmap count at 4 chunks (16 layers).
    assert_eq!(SPLATMAP_CHUNKS_PER_TILE, 4);
}

#[test]
fn upload_splatmap_chunk_writes_to_distinct_layers_on_real_adapter() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
    let bytes = vec![0x11u8; (33 * 33 * 4) as usize];
    // All 4 chunks for slot 0 should succeed without overlapping.
    for chunk_idx in 0..4 {
        let result = upload_tile_splatmap_chunk(&queue, &textures, 0, chunk_idx, &bytes);
        assert!(
            result.is_ok(),
            "chunk {chunk_idx} upload failed: {result:?}",
        );
    }
}

#[test]
fn upload_splatmap_chunk_rejects_index_past_chunks_per_tile() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
    let bytes = vec![0u8; (33 * 33 * 4) as usize];
    let err = upload_tile_splatmap_chunk(&queue, &textures, 0, 4, &bytes).unwrap_err();
    match err {
        UploadError::SlotOutOfRange { slot, capacity } => {
            assert_eq!(slot, 4);
            assert_eq!(capacity, SPLATMAP_CHUNKS_PER_TILE);
        }
        other => panic!("wrong error: {other:?}"),
    }
}

#[test]
fn pack_rect_rows_respects_bytes_per_texel() {
    // 3x3 source, 2 bytes per texel — emulate R16. Each texel
    // is two bytes; rect (1, 0, 2, 2) covers texels (1, 0),
    // (2, 0), (1, 1), (2, 1). Byte offsets: 2-3, 4-5, 8-9,
    // 10-11. So packed payload is [2, 3, 4, 5, 8, 9, 10, 11].
    let src: Vec<u8> = (0..18).collect();
    let rect = TexelRect::new(1, 0, 2, 2);
    let packed = pack_rect_rows(&src, 3, 2, rect);
    assert_eq!(packed, vec![2, 3, 4, 5, 8, 9, 10, 11]);
}

// -----------------------------------------------------------------
// Mip allocation + per-mip upload tests
// -----------------------------------------------------------------

#[test]
fn heightmap_mip_levels_for_returns_log2_plus_one() {
    // 1x1 -> 1 mip, 2x2 -> 2, 4x4 -> 3, 8x8 -> 4, 1024 -> 11.
    assert_eq!(heightmap_mip_levels_for(1), 1);
    assert_eq!(heightmap_mip_levels_for(2), 2);
    assert_eq!(heightmap_mip_levels_for(4), 3);
    assert_eq!(heightmap_mip_levels_for(8), 4);
    assert_eq!(heightmap_mip_levels_for(1024), 11);
    // Non-power-of-two rounds down to log2(floor) + 1.
    assert_eq!(heightmap_mip_levels_for(65), 7);
}

#[test]
fn heightmap_texture_supports_multiple_mip_levels() {
    let Some((device, _queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let mut alloc = default_alloc_for(&device);
    // 33 -> floor(log2(33)) + 1 = 6 mip levels. Request the full
    // chain so we exercise the wgpu mip allocation API.
    alloc.heightmap_mip_levels = heightmap_mip_levels_for(alloc.heightmap_resolution);
    let textures = allocate_terrain_textures(&device, alloc).expect("alloc mips");
    assert!(
        textures.heightmap_mip_count > 1,
        "test fixture must request a multi-mip allocation, got {}",
        textures.heightmap_mip_count,
    );
    assert_eq!(
        textures.heightmap_mip_count, alloc.heightmap_mip_levels,
        "allocation must preserve the requested mip count when within the natural limit",
    );
}

#[test]
fn upload_tile_heightmap_mip_writes_each_level_on_real_adapter() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let mut alloc = default_alloc_for(&device);
    alloc.heightmap_mip_levels = heightmap_mip_levels_for(alloc.heightmap_resolution);
    let bpt = alloc.heightmap_format.bytes_per_texel();
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    for mip in 0..textures.heightmap_mip_count {
        let res = crate::tile_loader::mip_resolution(alloc.heightmap_resolution, mip);
        let bytes = vec![mip as u8; (res as usize) * (res as usize) * bpt];
        let result = upload_tile_heightmap_mip(&queue, &textures, 0, mip, &bytes);
        assert!(result.is_ok(), "mip {mip} upload failed: {result:?}");
    }
}

#[test]
fn upload_tile_heightmap_mip_rejects_mip_past_count() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let alloc = default_alloc_for(&device); // 1 mip level by default.
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let bpt = alloc.heightmap_format.bytes_per_texel();
    let bytes = vec![0u8; (33 * 33) as usize * bpt];
    let err = upload_tile_heightmap_mip(&queue, &textures, 0, 5, &bytes).unwrap_err();
    assert!(matches!(err, UploadError::SlotOutOfRange { slot: 5, .. }));
}

// -----------------------------------------------------------------
// CPU-only tests (always run)
// -----------------------------------------------------------------

#[test]
fn array_texture_view_dim_is_d2_array() {
    assert_eq!(ARRAY_TEXTURE_VIEW_DIM, TextureViewDimension::D2Array);
}

#[test]
fn heightmap_texture_format_round_trip() {
    assert_eq!(
        heightmap_texture_format(HeightmapFormat::R16Unorm),
        TextureFormat::R16Unorm
    );
    assert_eq!(
        heightmap_texture_format(HeightmapFormat::R32Float),
        TextureFormat::R32Float
    );
}

// -----------------------------------------------------------------
// Precomputed normal map allocation + upload (spec §5 / §11)
// -----------------------------------------------------------------

#[test]
fn allocate_creates_terrain_normal_texture_with_tile_capacity_layers() {
    let Some((device, _queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let alloc = default_alloc_for(&device);
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    // Normal map sits in the same per-tile array-layer scheme as the
    // heightmap: one slot per tile, sized like the heightmap.
    assert_eq!(
        textures.terrain_normal.depth_or_array_layers(),
        alloc.tile_capacity
    );
    assert_eq!(textures.terrain_normal.width(), alloc.heightmap_resolution);
    assert_eq!(textures.terrain_normal.height(), alloc.heightmap_resolution);
    assert_eq!(textures.terrain_normal.format(), TextureFormat::Rgba8Unorm);
    // Vertex stage samples LOD 0 explicitly; reserving extra mips
    // would just waste memory without benefiting the runtime.
    assert_eq!(textures.terrain_normal.mip_level_count(), 1);
}

#[test]
fn upload_tile_normal_map_round_trip_on_real_adapter() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let alloc = default_alloc_for(&device);
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let res = alloc.heightmap_resolution;
    let bytes = vec![0x80u8; (res * res) as usize * 4];
    let result = upload_tile_normal_map(&queue, &textures, 0, &bytes);
    assert!(result.is_ok(), "upload failed: {result:?}");
}

#[test]
fn upload_tile_normal_map_rejects_wrong_size() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
    let err = upload_tile_normal_map(&queue, &textures, 0, &[0u8; 7]).unwrap_err();
    assert!(matches!(
        err,
        UploadError::ByteCountMismatch {
            label: "normal_map",
            ..
        }
    ));
}

#[test]
fn upload_tile_normal_map_rejects_out_of_range_slot() {
    let Some((device, queue)) = try_device() else {
        eprintln!("skipping (no adapter)");
        return;
    };
    let alloc = default_alloc_for(&device);
    let textures = allocate_terrain_textures(&device, alloc).unwrap();
    let res = alloc.heightmap_resolution;
    let bytes = vec![0u8; (res * res) as usize * 4];
    let err = upload_tile_normal_map(&queue, &textures, 99, &bytes).unwrap_err();
    assert!(matches!(err, UploadError::SlotOutOfRange { slot: 99, .. }));
}

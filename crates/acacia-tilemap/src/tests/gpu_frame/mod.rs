use super::*;

#[test]
fn buffer_capacity_is_power_of_two_with_a_small_allocation_floor() {
    assert_eq!(next_buffer_capacity(0), 64);
    assert_eq!(next_buffer_capacity(1), 64);
    assert_eq!(next_buffer_capacity(64), 64);
    assert_eq!(next_buffer_capacity(65), 128);
    assert_eq!(next_buffer_capacity(257), 512);
}

#[test]
fn upload_buffer_reuses_capacity_and_skips_unchanged_payloads() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let usage = acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST;
    let mut buffer = GpuUploadBuffer::new(usage);

    buffer.write(&gpu, "tilemap-test", &[1; 16], true).unwrap();
    assert_eq!(buffer.capacity, 64);
    assert_eq!(buffer.buffer_revision, 1);
    assert_eq!(buffer.write_revision, 1);

    buffer.write(&gpu, "tilemap-test", &[1; 16], false).unwrap();
    assert_eq!(buffer.buffer_revision, 1);
    assert_eq!(buffer.write_revision, 1);

    buffer.write(&gpu, "tilemap-test", &[2; 16], true).unwrap();
    assert_eq!(buffer.buffer_revision, 1);
    assert_eq!(buffer.write_revision, 2);

    buffer.write(&gpu, "tilemap-test", &[3; 68], true).unwrap();
    assert_eq!(buffer.capacity, 128);
    assert_eq!(buffer.buffer_revision, 2);
    assert_eq!(buffer.write_revision, 3);
}

#[test]
fn shared_view_layout_clone_preserves_pipeline_identity() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let sprite_layout = acacia_render2d::view_bind_group_layout(&gpu).unwrap();
    let shared_layout = sprite_layout.clone();
    let duplicate_layout = acacia_render2d::view_bind_group_layout(&gpu).unwrap();

    assert_eq!(sprite_layout, shared_layout);
    assert_ne!(sprite_layout, duplicate_layout);
}

#[cfg(feature = "shader-authoring")]
fn tilemap_shader_library() -> acacia_shader::ShaderLibrary {
    acacia_shader_aot::build_shader_library(
        &[("acacia-tilemap", crate::TILEMAP_DISPLAY_SHADER_VARIANTS)],
        &[acacia_core::ShaderBackend::native_for_target_os(std::env::consts::OS)],
    )
    .unwrap()
}

fn prepare_collected_tilemap(grid_size: glam::IVec2, atlas_texture: Option<GpuTextureId>) -> CollectedTilemap {
    use acacia_core::{Aabb2D, AssetId, RectInt};
    use acacia_loader::Handle;
    use acacia_render2d::TextureAtlas;
    use glam::{UVec2, Vec2};

    let cell_count = (grid_size.x * grid_size.y) as usize;
    let tileset = crate::tileset::Tileset {
        atlas: Handle::<TextureAtlas>::new(AssetId::new()),
        tile_size: UVec2::splat(16),
        tiles: vec![crate::tileset::TileDef::from_rect(Aabb2D::new(
            Vec2::ZERO,
            Vec2::splat(16.0),
        ))],
    };
    let atlas = TextureAtlas {
        width: 16,
        height: 16,
        gpu_texture: atlas_texture,
        ..Default::default()
    };
    let tilemap = crate::tilemap::Tilemap2D::with_tiles(
        Handle::new(AssetId::new()),
        Handle::new(AssetId::new()),
        RectInt::new(glam::IVec2::ZERO, grid_size),
        0,
        0,
        vec![crate::tile_data::TileCell::new(0); cell_count],
    )
    .unwrap();
    crate::frame_prep::prepare_tilemap(
        &tilemap,
        &tileset,
        &atlas,
        0,
        Vec2::ZERO,
        16.0,
        Aabb2D::new(Vec2::splat(-16.0), Vec2::splat(32.0)),
    )
    .unwrap()
}

#[test]
fn slot_upload_reuploads_tile_uvs_only_when_upload_key_changes() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let info_tiles_bgl = crate::pipeline::info_tiles_bind_group_layout(&gpu).unwrap();
    let mut collected = prepare_collected_tilemap(glam::IVec2::ONE, None);

    let mut slot = TilemapGpuSlot::new();
    slot.upload(&gpu, &info_tiles_bgl, &collected).unwrap();
    assert_eq!(slot.tile_uvs.write_revision, 1);

    slot.upload(&gpu, &info_tiles_bgl, &collected).unwrap();
    assert_eq!(slot.tile_uvs.write_revision, 1);

    collected.upload_keys.tile_uvs.animation_step = 1;
    slot.upload(&gpu, &info_tiles_bgl, &collected).unwrap();
    assert_eq!(slot.tile_uvs.write_revision, 2);
}

#[cfg(feature = "shader-authoring")]
#[test]
fn upload_populates_one_draw_for_a_visible_tilemap_with_atlas_texture() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let library = tilemap_shader_library();
    let view_bgl = acacia_render2d::view_bind_group_layout(&gpu).unwrap();
    let settings = acacia_render::target_settings::RenderTargetSettings::default();
    let resources = TilemapRenderResources::new(&gpu, &library, &settings, &view_bgl).unwrap();

    let mut textures = TextureStore::new();
    let atlas_texture = textures.create(
        &gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8UnormSrgb,
            acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
        )
        .with_label("tilemap-upload-test-atlas"),
    );

    let collected = prepare_collected_tilemap(glam::IVec2::splat(2), Some(atlas_texture));
    let mut prepared = TilemapPreparedFrame::new();
    prepared.tilemaps.push(collected);

    let mut gpu_frame = TilemapGpuPreparedFrame::new();
    gpu_frame.upload(&gpu, &resources, &textures, &prepared).unwrap();

    assert_eq!(gpu_frame.draws().len(), 1);
    let draw = &gpu_frame.draws()[0];
    assert_eq!(draw.prepared_index, 0);
    assert_eq!(draw.cell_count, 4);
    assert_eq!(gpu_frame.slots.len(), 1);
    let slot_bg = gpu_frame.slots[0].bind_group.as_ref().expect("slot bind group built");
    assert!(Arc::ptr_eq(&draw.info_tiles_bind_group, slot_bg));
    let atlas_bg = gpu_frame
        .atlas_bind_groups
        .get(&atlas_texture)
        .expect("atlas bind group cached");
    assert!(Arc::ptr_eq(&draw.atlas_bind_group, atlas_bg));
}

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

#[test]
fn slot_upload_reuploads_tile_uvs_only_when_upload_key_changes() {
    use acacia_core::{Aabb2D, AssetId, RectInt};
    use acacia_loader::Handle;
    use acacia_render2d::TextureAtlas;
    use glam::{IVec2, UVec2, Vec2};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let info_tiles_bgl = crate::pipeline::info_tiles_bind_group_layout(&gpu).unwrap();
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
        ..Default::default()
    };
    let tilemap = crate::tilemap::Tilemap2D::with_tiles(
        Handle::new(AssetId::new()),
        Handle::new(AssetId::new()),
        RectInt::new(IVec2::ZERO, IVec2::ONE),
        0,
        0,
        vec![crate::tile_data::TileCell::new(0)],
    )
    .unwrap();
    let mut collected = crate::frame_prep::prepare_tilemap(
        &tilemap,
        &tileset,
        &atlas,
        0,
        Vec2::ZERO,
        16.0,
        Aabb2D::new(Vec2::splat(-16.0), Vec2::splat(32.0)),
    )
    .unwrap();

    let mut slot = TilemapGpuSlot::new();
    slot.upload(&gpu, &info_tiles_bgl, &collected).unwrap();
    assert_eq!(slot.tile_uvs.write_revision, 1);

    slot.upload(&gpu, &info_tiles_bgl, &collected).unwrap();
    assert_eq!(slot.tile_uvs.write_revision, 1);

    collected.upload_keys.tile_uvs.animation_step = 1;
    slot.upload(&gpu, &info_tiles_bgl, &collected).unwrap();
    assert_eq!(slot.tile_uvs.write_revision, 2);
}

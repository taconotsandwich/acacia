use crate::engine::tilemap2d::Tilemap2DHandles;
#[cfg(feature = "shader-authoring")]
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, RectInt, Vector2, Vector2Int};
use acacia_loader::Handle;
use glam::IVec2;

use super::cell_grid::{CELL_BYTES, TilemapCellGrid, WRITE_CHUNK_CELLS, row_runs, storage_binding_limit};
use super::*;

use crate::tile_data::{TileCell2D, TileData2D};
use crate::tilemap::TilemapProjection;
use crate::tileset::Tileset2D;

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
fn upload_buffer_reuses_exact_capacity_without_reallocating() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let usage = acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST;
    let mut buffer = GpuUploadBuffer::new(usage);

    buffer.write(&gpu, "tilemap-test", &[1; 16], true).unwrap();
    assert_eq!(buffer.capacity, 64);
    assert_eq!(buffer.buffer_revision, 1);
    assert_eq!(buffer.write_revision, 1);

    buffer.write(&gpu, "tilemap-test", &[2; 64], true).unwrap();
    assert_eq!(buffer.capacity, 64);
    assert_eq!(buffer.buffer_revision, 1);
    assert_eq!(buffer.write_revision, 2);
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

fn prepare_collected_tilemap(
    entity: Entity,
    grid_size: IVec2,
    atlas_texture: Option<GpuTextureId>,
) -> (Tilemap2D, CollectedTilemap) {
    use acacia_core::Rect;
    use acacia_render2d::TextureAtlas;
    use glam::{UVec2, Vec2};

    let cell_count = (grid_size.x * grid_size.y) as usize;
    let tileset = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::splat(16),
        vec![crate::tileset::TileDef2D::from_rect(Rect::from_min_max(
            Vector2::ZERO,
            Vector2::splat(16.0),
        ))],
    );
    let atlas = acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
        width: 16,
        height: 16,
        gpu_texture: atlas_texture,
        ..Default::default()
    });
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(Handle::new(AssetId::new()))
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(
            TileData2D::new(
                RectInt::new(Vector2Int::ZERO, grid_size.to_script()),
                vec![TileCell2D::new(0); cell_count],
            )
            .unwrap(),
        );
    let collected = crate::frame_prep::prepare_tilemap(
        entity,
        &tilemap,
        &tileset,
        &atlas,
        0,
        Vec2::ZERO,
        16.0,
        Rect::from_min_max(Vector2::splat(-16.0), Vector2::splat(32.0)),
    )
    .unwrap();
    (tilemap, collected)
}

#[test]
fn slot_upload_reuploads_tile_uvs_only_when_upload_key_changes() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let info_tiles_bgl = crate::pipeline::info_tiles_bind_group_layout(&gpu).unwrap();
    let (tilemap, mut collected) = prepare_collected_tilemap(Entity::new(1, 0), IVec2::ONE, None);
    let limit = storage_binding_limit(&gpu);
    let mut scratch = Vec::new();
    let mut slot = TilemapGpuSlot::new();
    let mut upload = |slot: &mut TilemapGpuSlot, collected: &CollectedTilemap| {
        slot.upload(&gpu, &info_tiles_bgl, collected, &tilemap, limit, &mut scratch)
            .unwrap()
            .expect("a 1x1 cell grid fits a storage binding")
    };

    upload(&mut slot, &collected);
    assert_eq!(slot.tile_uvs.write_revision, 1);

    upload(&mut slot, &collected);
    assert_eq!(slot.tile_uvs.write_revision, 1);

    collected.upload_keys.tile_uvs.animation_step = 1;
    upload(&mut slot, &collected);
    assert_eq!(slot.tile_uvs.write_revision, 2);
}

#[test]
fn slot_upload_draws_nothing_for_a_grid_over_the_binding_limit() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let info_tiles_bgl = crate::pipeline::info_tiles_bind_group_layout(&gpu).unwrap();
    let (tilemap, collected) = prepare_collected_tilemap(Entity::new(1, 0), IVec2::splat(3), None);
    let mut scratch = Vec::new();
    let mut slot = TilemapGpuSlot::new();

    let refused = slot
        .upload(&gpu, &info_tiles_bgl, &collected, &tilemap, 64, &mut scratch)
        .unwrap();
    assert!(refused.is_none(), "nine cells take 72 bytes");
    assert!(slot.bind_group.is_none());
    assert_eq!(slot.info.write_revision, 0, "a refused draw uploads nothing");

    let drawn = slot
        .upload(&gpu, &info_tiles_bgl, &collected, &tilemap, 72, &mut scratch)
        .unwrap();
    assert!(drawn.is_some());
}

/// Render resources, and a texture store holding a 16x16 atlas, on `gpu`.
#[cfg(feature = "shader-authoring")]
fn upload_resources(gpu: &GpuDevice) -> (TilemapRenderResources, TextureStore, GpuTextureId) {
    let library = tilemap_shader_library();
    let view_bgl = acacia_render2d::view_bind_group_layout(gpu).unwrap();
    let settings = acacia_render::target_settings::RenderTargetSettings::default();
    let resources = TilemapRenderResources::new(gpu, &library, &settings, &view_bgl).unwrap();

    let mut textures = TextureStore::new();
    let atlas_texture = textures.create(
        gpu,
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
    (resources, textures, atlas_texture)
}

/// A world holding one 2x2 tilemap, and the frame that prepared it.
#[cfg(feature = "shader-authoring")]
fn world_with_prepared_tilemap(atlas_texture: GpuTextureId) -> (World, Entity, TilemapPreparedFrame) {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    let entity = world.spawn();
    let (tilemap, collected) = prepare_collected_tilemap(entity, IVec2::splat(2), Some(atlas_texture));
    world.add_component(entity, tilemap);
    let mut prepared = TilemapPreparedFrame::new();
    prepared.tilemaps.push(collected);
    (world, entity, prepared)
}

#[test]
fn upload_system_leaves_an_empty_frame_without_a_device() {
    let mut world = World::new();

    upload_tilemap_gpu_frame_system(&mut world);

    assert!(world.resource::<TilemapGpuPreparedFrame>().draws().is_empty());
}

#[cfg(feature = "shader-authoring")]
#[test]
fn upload_system_draws_the_prepared_frame_and_clears_without_one() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let (resources, textures, atlas_texture) = upload_resources(&gpu);
    let (mut world, _, prepared) = world_with_prepared_tilemap(atlas_texture);
    world.insert_resource(gpu);
    world.insert_resource(resources);
    world.insert_resource(textures);
    world.insert_resource(prepared);

    upload_tilemap_gpu_frame_system(&mut world);
    assert_eq!(world.resource::<TilemapGpuPreparedFrame>().draws().len(), 1);

    world.remove_resource::<TilemapPreparedFrame>();
    upload_tilemap_gpu_frame_system(&mut world);
    assert!(world.resource::<TilemapGpuPreparedFrame>().draws().is_empty());
}

#[cfg(feature = "shader-authoring")]
#[test]
fn upload_keeps_a_slot_per_tilemap_entity_while_it_holds_a_tilemap() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let (resources, textures, atlas_texture) = upload_resources(&gpu);
    let (mut world, entity, prepared) = world_with_prepared_tilemap(atlas_texture);

    let mut gpu_frame = TilemapGpuPreparedFrame::new();
    gpu_frame
        .upload(&world, &gpu, &resources, &textures, &prepared)
        .unwrap();

    assert_eq!(gpu_frame.draws().len(), 1);
    let draw = &gpu_frame.draws()[0];
    assert_eq!(draw.prepared_index, 0);
    assert_eq!(draw.vertex_range, 0..24);
    assert_eq!(gpu_frame.slots.len(), 1);
    let slot_bg = gpu_frame.slots[&entity]
        .bind_group
        .as_ref()
        .expect("slot bind group built");
    assert!(Arc::ptr_eq(&draw.info_tiles_bind_group, slot_bg));
    let atlas_bg = gpu_frame
        .atlas_bind_groups
        .get(&(atlas_texture, prepared.tilemaps[0].atlas_filter_mode))
        .expect("atlas bind group cached");
    assert!(Arc::ptr_eq(&draw.atlas_bind_group, atlas_bg));

    // Out of view the tilemap keeps its resident grid; without its
    // `Tilemap2D` the entity gives it up.
    gpu_frame
        .upload(&world, &gpu, &resources, &textures, &TilemapPreparedFrame::new())
        .unwrap();
    assert!(gpu_frame.draws().is_empty());
    assert!(gpu_frame.slots.contains_key(&entity));

    world.remove_component::<Tilemap2D>(entity);
    gpu_frame
        .upload(&world, &gpu, &resources, &textures, &prepared)
        .unwrap();
    assert!(gpu_frame.draws().is_empty());
    assert!(gpu_frame.slots.is_empty());
}

fn tilemap(bounds: RectInt) -> Tilemap2D {
    Tilemap2D::default()
        .with_tileset_handle(Handle::<Tileset2D>::new(AssetId::new()))
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
        .with_cell_bounds(bounds)
        .unwrap()
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RectInt {
    RectInt::new(Vector2Int::new(x, y), Vector2Int::new(w, h))
}

/// The grid's first `cells` cells as the GPU holds them.
fn resident_cells(gpu: &GpuDevice, grid: &TilemapCellGrid, cells: usize) -> Vec<[u32; 2]> {
    let bytes = pollster::block_on(gpu.read_buffer(grid.buffer(), 0..cells as u64 * CELL_BYTES, None))
        .expect("read back the cell grid");
    let (resident, rest) = bytes.as_chunks::<{ CELL_BYTES as usize }>();
    assert!(rest.is_empty(), "the read back covers whole cells");
    resident
        .iter()
        .map(|cell| {
            [
                u32::from_le_bytes([cell[0], cell[1], cell[2], cell[3]]),
                u32::from_le_bytes([cell[4], cell[5], cell[6], cell[7]]),
            ]
        })
        .collect()
}

fn expected_cells(tilemap: &Tilemap2D) -> Vec<[u32; 2]> {
    tilemap.tiles().iter().map(|cell| cell.gpu_words()).collect()
}

/// Upload counts as `(full uploads, row writes)`.
fn writes(grid: &TilemapCellGrid) -> (u64, u64) {
    (grid.full_uploads, grid.row_writes)
}

/// Sync `grid` to `map` under the device's own binding limit.
fn sync(gpu: &GpuDevice, grid: &mut TilemapCellGrid, map: &Tilemap2D) -> bool {
    grid.sync(gpu, map, storage_binding_limit(gpu), &mut Vec::new())
        .expect("sync the cell grid")
}

#[test]
fn cell_grid_words_unset_the_occupied_flag_of_empty_cells() {
    assert_eq!(TileCell2D::EMPTY.gpu_words(), [0, 0]);
    assert_eq!(TileCell2D::new(0).gpu_words(), [0, 0b1000]);
    assert_eq!(TileCell2D::new(1).gpu_words(), [1, 0b1000]);
}

#[test]
fn cell_grid_words_preserve_every_transform_combination() {
    let words: Vec<[u32; 2]> = [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (true, true, false),
        (false, false, true),
        (true, false, true),
        (false, true, true),
        (true, true, true),
    ]
    .into_iter()
    .map(|(horizontal, vertical, diagonal)| TileCell2D::transformed(5, horizontal, vertical, diagonal).gpu_words())
    .collect();
    assert_eq!(
        words,
        [
            [5, 0b1000],
            [5, 0b1001],
            [5, 0b1010],
            [5, 0b1011],
            [5, 0b1100],
            [5, 0b1101],
            [5, 0b1110],
            [5, 0b1111],
        ]
    );
}

#[test]
fn cell_grid_words_carry_the_tint_above_the_flags() {
    assert_eq!(TileCell2D::new(5).with_tint(1).gpu_words(), [5, 0x0108]);
    assert_eq!(
        TileCell2D::transformed(5, true, true, true).with_tint(255).gpu_words(),
        [5, 0xFF0F]
    );
    assert_eq!(
        TileCell2D::new(u32::MAX).with_tint(0x5A).gpu_words(),
        [u32::MAX, 0x5A08]
    );
    assert_eq!(TileCell2D::EMPTY.with_tint(7).gpu_words(), [0, 0]);
}

#[test]
fn cell_grid_rewrites_only_the_row_a_tint_changes() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut map = tilemap(rect(0, 0, 2, 3));
    map.set_tile(Vector2Int::new(1, 2), TileCell2D::new(4)).unwrap();
    let mut grid = TilemapCellGrid::new();
    assert!(sync(&gpu, &mut grid, &map));
    assert_eq!(writes(&grid), (1, 0));

    map.set_tint(Vector2Int::new(1, 2), 200);
    assert!(sync(&gpu, &mut grid, &map));
    assert_eq!(writes(&grid), (1, 1));
    assert_eq!(grid.written_cells, 6 + 2);
    assert_eq!(resident_cells(&gpu, &grid, 6), expected_cells(&map));
    assert_eq!(resident_cells(&gpu, &grid, 6)[5], [4, 0xC808]);
}

#[test]
fn slot_upload_rewrites_the_tint_table_only_when_the_tint_changes() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let info_tiles_bgl = crate::pipeline::info_tiles_bind_group_layout(&gpu).unwrap();
    let (mut tilemap, collected) = prepare_collected_tilemap(Entity::new(1, 0), IVec2::ONE, None);
    let limit = storage_binding_limit(&gpu);
    let mut scratch = Vec::new();
    let mut slot = TilemapGpuSlot::new();
    let mut upload = |slot: &mut TilemapGpuSlot, tilemap: &Tilemap2D| {
        slot.upload(&gpu, &info_tiles_bgl, &collected, tilemap, limit, &mut scratch)
            .unwrap()
            .expect("a 1x1 cell grid fits a storage binding")
    };

    let first = upload(&mut slot, &tilemap);
    assert_eq!(slot.tint.write_revision, 1);
    assert_eq!(slot.tint.capacity, 4096, "one vec4 per tint index");

    tilemap.set_tint(Vector2Int::ZERO, 3);
    let second = upload(&mut slot, &tilemap);
    assert_eq!(slot.tint.write_revision, 1, "a cell's tint index is in the cell grid");
    assert!(Arc::ptr_eq(&first, &second));

    tilemap
        .set_tint_palette(&[acacia_core::Color::WHITE, acacia_core::Color::RED])
        .unwrap();
    upload(&mut slot, &tilemap);
    assert_eq!(slot.tint.write_revision, 2);

    tilemap.set_color(acacia_core::Color::new(1.0, 1.0, 1.0, 0.5));
    let last = upload(&mut slot, &tilemap);
    assert_eq!(slot.tint.write_revision, 3);
    assert!(
        Arc::ptr_eq(&first, &last),
        "a rewrite keeps the buffer and its bind group"
    );

    let entries = slot.tint_table.entries();
    assert_eq!(entries[0], [1.0, 1.0, 1.0, 0.5]);
    assert_eq!(entries[1], [1.0, 0.0, 0.0, 0.5]);
    assert_eq!(entries[255], [1.0, 1.0, 1.0, 0.5]);
}

#[test]
fn dirty_rows_merge_into_contiguous_runs() {
    assert_eq!(
        row_runs(&[0, 1, 2, 5, 7, 8]).collect::<Vec<_>>(),
        [(0, 3), (5, 6), (7, 9)]
    );
    assert_eq!(row_runs(&[4]).collect::<Vec<_>>(), [(4, 5)]);
    assert_eq!(row_runs(&[]).count(), 0);
}

#[test]
fn cell_grid_uploads_once_then_writes_only_dirty_row_runs() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut map = tilemap(rect(-2, 3, 4, 4));
    map.set_tile(Vector2Int::new(-2, 3), TileCell2D::new(1)).unwrap();
    map.set_tile(Vector2Int::new(1, 6), TileCell2D::transformed(2, true, false, true))
        .unwrap();
    let mut grid = TilemapCellGrid::new();

    assert!(sync(&gpu, &mut grid, &map));
    assert_eq!(writes(&grid), (1, 0));
    assert_eq!(grid.written_cells, 16);
    assert_eq!(resident_cells(&gpu, &grid, 16), expected_cells(&map));

    assert!(sync(&gpu, &mut grid, &map));
    assert_eq!(writes(&grid), (1, 0), "an unchanged tilemap writes nothing");

    // Local rows 0 and 2: two separate runs of one row each.
    map.set_tile(Vector2Int::new(0, 3), TileCell2D::new(3)).unwrap();
    map.set_tile(Vector2Int::new(-1, 5), TileCell2D::new(4)).unwrap();
    assert!(sync(&gpu, &mut grid, &map));
    assert_eq!(writes(&grid), (1, 2));
    assert_eq!(grid.written_cells, 16 + 2 * 4, "only the dirty rows are written");
    assert_eq!(resident_cells(&gpu, &grid, 16), expected_cells(&map));

    // Local rows 1, 2 and 3, one of them cleared: one run.
    map.set_tile(Vector2Int::new(1, 4), TileCell2D::new(5)).unwrap();
    map.set_tile(Vector2Int::new(-2, 5), TileCell2D::new(6)).unwrap();
    map.set_tile(Vector2Int::new(1, 6), TileCell2D::EMPTY).unwrap();
    assert!(sync(&gpu, &mut grid, &map));
    assert_eq!(writes(&grid), (1, 3));
    assert_eq!(grid.written_cells, 16 + 2 * 4 + 3 * 4);
    assert_eq!(resident_cells(&gpu, &grid, 16), expected_cells(&map));

    map.set_projection(TilemapProjection::Isometric);
    assert!(sync(&gpu, &mut grid, &map));
    assert_eq!(writes(&grid), (1, 3), "metadata leaves the cells alone");
}

#[test]
fn cell_grid_rewrites_in_full_when_the_bounds_change() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut map = tilemap(rect(0, 0, 2, 2));
    map.set_tile(Vector2Int::new(1, 1), TileCell2D::new(1)).unwrap();
    let mut grid = TilemapCellGrid::new();
    assert!(sync(&gpu, &mut grid, &map));
    let first_buffer = grid.buffer_revision;

    // Growing the bounds restrides every row and outgrows the buffer.
    map.set_tile(Vector2Int::new(9, 0), TileCell2D::new(2)).unwrap();
    assert!(sync(&gpu, &mut grid, &map));
    assert_eq!(writes(&grid), (2, 0));
    assert_ne!(grid.buffer_revision, first_buffer, "20 cells outgrow 64 bytes");
    assert_eq!(resident_cells(&gpu, &grid, 20), expected_cells(&map));

    // Shrinking keeps the buffer but restrides the rows too.
    let grown_buffer = grid.buffer_revision;
    map.resize_bounds(rect(0, 0, 3, 2)).unwrap();
    map.set_tile(Vector2Int::new(2, 1), TileCell2D::new(3)).unwrap();
    assert!(sync(&gpu, &mut grid, &map));
    assert_eq!(writes(&grid), (3, 0));
    assert_eq!(grid.buffer_revision, grown_buffer);
    assert_eq!(resident_cells(&gpu, &grid, 6), expected_cells(&map));
}

#[test]
fn cell_grid_rewrites_in_full_for_a_tilemap_of_another_history() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut map = tilemap(rect(0, 0, 4, 4));
    map.set_tile(Vector2Int::new(1, 1), TileCell2D::new(1)).unwrap();
    let mut grid = TilemapCellGrid::new();
    assert!(sync(&gpu, &mut grid, &map));

    // A replacing component over the same bounds, edited past the uploaded
    // revision: its rows since then say nothing about the grid's cells.
    let mut built = tilemap(map.cell_bounds());
    for x in 0..4 {
        built.set_tile(Vector2Int::new(x, 0), TileCell2D::new(7)).unwrap();
    }
    assert!(built.content_revision() > map.content_revision());
    assert!(sync(&gpu, &mut grid, &built));
    assert_eq!(writes(&grid), (2, 0));
    assert_eq!(resident_cells(&gpu, &grid, 16), expected_cells(&built));

    // A clone shares the cells it was cloned with, not the edits after.
    let mut clone = built.clone();
    built.set_tile(Vector2Int::new(0, 3), TileCell2D::new(8)).unwrap();
    assert!(sync(&gpu, &mut grid, &built));
    assert_eq!(writes(&grid), (2, 1));
    clone.set_tile(Vector2Int::new(3, 2), TileCell2D::new(9)).unwrap();
    clone.set_tile(Vector2Int::new(3, 1), TileCell2D::new(9)).unwrap();
    assert!(sync(&gpu, &mut grid, &clone));
    assert_eq!(writes(&grid), (3, 1));
    assert_eq!(resident_cells(&gpu, &grid, 16), expected_cells(&clone));
}

#[test]
fn cell_grid_uploads_a_grid_larger_than_one_write_chunk() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let width = 1025;
    let height = WRITE_CHUNK_CELLS / 1024 + 1;
    let cells = (0..width * height).map(|cell| TileCell2D::new(cell as u32)).collect();
    let map = Tilemap2D::default()
        .with_tileset_handle(Handle::new(AssetId::new()))
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(TileData2D::new(rect(0, 0, width as i32, height as i32), cells).unwrap());
    assert!(map.tiles().len() > WRITE_CHUNK_CELLS);
    let mut grid = TilemapCellGrid::new();

    assert!(sync(&gpu, &mut grid, &map));
    assert_eq!(writes(&grid), (1, 0));
    assert_eq!(resident_cells(&gpu, &grid, map.tiles().len()), expected_cells(&map));
}

#[test]
fn cell_grid_refuses_a_grid_over_the_binding_limit() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let map = tilemap(rect(0, 0, 3, 3));
    let mut grid = TilemapCellGrid::new();
    let mut scratch = Vec::new();

    assert!(
        !grid.sync(&gpu, &map, 64, &mut scratch).unwrap(),
        "nine cells take 72 bytes"
    );
    assert_eq!(grid.rejected_bytes, Some(72), "the refusal is warned about once");
    assert_eq!(writes(&grid), (0, 0));
    assert_eq!(grid.buffer_revision, 0);

    assert!(grid.sync(&gpu, &map, 72, &mut scratch).unwrap());
    assert_eq!(grid.rejected_bytes, None);
    assert_eq!(writes(&grid), (1, 0));
    assert_eq!(resident_cells(&gpu, &grid, 9), expected_cells(&map));
}

#[cfg(feature = "shader-authoring")]
#[path = "render_support.rs"]
mod render_support;

#[cfg(feature = "shader-authoring")]
#[test]
fn ysort_tilemap_interleaves_north_and_south_rows_around_ysort_sprite() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let adapter = gpu.adapter_info().name.clone();
    let pixels = render_support::render_ysort_interleave_scene(&gpu);
    let pixel = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * 64 + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    let north_overlap = pixel(32, 24);
    let south_overlap = pixel(32, 40);
    let north_side = pixel(24, 24);
    assert!(
        north_overlap[1] > 200 && north_overlap[0] < 20 && north_overlap[2] < 20,
        "adapter={adapter}: north row must draw behind YSort sprite (expected green at (32, 24), got {north_overlap:?})"
    );
    assert!(
        south_overlap[2] > 200 && south_overlap[0] < 20 && south_overlap[1] < 20,
        "adapter={adapter}: south row must draw in front of sprite (expected blue at (32, 40), got {south_overlap:?})"
    );
    assert!(
        north_side[0] > 200 && north_side[1] < 20 && north_side[2] < 20,
        "adapter={adapter}: unobstructed north tile must stay red at (24, 24), got {north_side:?}"
    );
}

#[cfg(feature = "shader-authoring")]
#[test]
fn ysort_tilemap_reuses_single_info_and_atlas_bind_group_across_slices() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let (resources, textures, atlas_texture) = upload_resources(&gpu);
    let (world, entity, mut prepared) = world_with_prepared_tilemap(atlas_texture);
    let info = prepared.tilemaps[0].info;
    let tilemap = world.get_component::<Tilemap2D>(entity).unwrap().clone();
    prepared.tilemaps[0].sort_mode = crate::frame_prep::TilemapSortMode::YSort;
    prepared.tilemaps[0].draw_slices = crate::frame_prep::build_tilemap_draw_slices(
        &tilemap,
        &info,
        SortLayer::new(0),
        SortOrder::new(0),
        0,
        crate::frame_prep::TilemapSortMode::YSort,
    );

    let mut gpu_frame = TilemapGpuPreparedFrame::new();
    gpu_frame
        .upload(&world, &gpu, &resources, &textures, &prepared)
        .unwrap();

    assert_eq!(gpu_frame.draws().len(), 2, "2x2 YSort tilemap emits 2 row slices");
    assert_eq!(gpu_frame.slots.len(), 1, "one resident GPU slot for all slices");
    assert!(Arc::ptr_eq(
        &gpu_frame.draws()[0].info_tiles_bind_group,
        &gpu_frame.draws()[1].info_tiles_bind_group
    ));
    assert!(Arc::ptr_eq(
        &gpu_frame.draws()[0].atlas_bind_group,
        &gpu_frame.draws()[1].atlas_bind_group
    ));
    assert!(Arc::ptr_eq(
        &gpu_frame.draws()[0].normal_bind_group,
        &gpu_frame.draws()[1].normal_bind_group
    ));
    assert_eq!(gpu_frame.draws()[0].vertex_range, 0..12);
    assert_eq!(gpu_frame.draws()[1].vertex_range, 12..24);
}

#[cfg(feature = "shader-authoring")]
#[test]
fn isometric_tilemap_ysort_interleaves_diagonals_around_ysort_sprite() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let adapter = gpu.adapter_info().name.clone();
    let pixels = render_support::render_isometric_ysort_interleave_scene(&gpu);
    let pixel = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * 64 + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    let diag0_overlap = pixel(32, 24);
    let diag2_overlap = pixel(32, 40);
    let diag0_side = pixel(26, 24);
    assert!(
        diag0_overlap[1] > 200 && diag0_overlap[0] < 20 && diag0_overlap[2] < 20,
        "adapter={adapter}: isometric diagonal 0 must draw behind YSort sprite, got {diag0_overlap:?}"
    );
    assert!(
        diag2_overlap[2] > 200 && diag2_overlap[0] < 20 && diag2_overlap[1] < 20,
        "adapter={adapter}: isometric diagonal 2 must draw in front of YSort sprite, got {diag2_overlap:?}"
    );
    assert!(
        diag0_side[0] > 200 && diag0_side[1] < 20 && diag0_side[2] < 20,
        "adapter={adapter}: unobstructed isometric diagonal 0 must stay red, got {diag0_side:?}"
    );
}

#[cfg(feature = "shader-authoring")]
#[test]
fn tileset_filter_mode_nearest_and_linear_render_distinct_sampling_in_same_frame() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let adapter = gpu.adapter_info().name.clone();
    let pixels = render_support::render_filter_mode_comparison_scene(&gpu);
    let pixel = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * 64 + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    // Left tilemap (FilterMode::Linear) covers x in [8, 24), y in [8, 24).
    let linear_left = pixel(14, 16);
    let linear_right = pixel(18, 16);
    assert!(
        linear_left[0] > 20 && linear_left[0] < 235,
        "adapter={adapter}: linear tileset at x=14 should interpolate between black and white, got {linear_left:?}"
    );
    assert!(
        linear_right[0] > linear_left[0] && linear_right[0] < 245,
        "adapter={adapter}: linear tileset at x=18 should be strictly brighter than x=14, got {linear_right:?}"
    );
    for x in 8..24 {
        let p = pixel(x, 16);
        assert!(
            p[1].abs_diff(p[0]) <= 2,
            "adapter={adapter}: adjacent green tile bled into linear tile at x={x}: {p:?}"
        );
    }

    // Right tilemap (FilterMode::Nearest) covers x in [40, 56), y in [8, 24).
    assert_eq!(
        pixel(46, 16),
        [0, 0, 0, 255],
        "adapter={adapter}: nearest tileset left half must stay sharp black"
    );
    assert_eq!(
        pixel(50, 16),
        [255, 255, 255, 255],
        "adapter={adapter}: nearest tileset right half must stay sharp white"
    );
}

#[cfg(feature = "shader-authoring")]
#[test]
fn lit_tilemap_samples_companion_normal_map_and_transforms_flipped_tile_normals() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let adapter = gpu.adapter_info().name.clone();

    let fallback = render_support::render_lit_normals_scene(&gpu, vec![TileCell2D::new(0)], None);
    let flat = fallback[0];
    assert!(
        flat[0].abs() < 0.02 && flat[1].abs() < 0.02 && (flat[2] - 1.0).abs() < 0.02,
        "adapter={adapter}: fallback normal without companion map must be (0, 0, 1), got {flat:?}"
    );

    let texel = [230u8, 179, 204, 255];
    let raw = glam::Vec3::new(
        texel[0] as f32 / 255.0 * 2.0 - 1.0,
        texel[1] as f32 / 255.0 * 2.0 - 1.0,
        texel[2] as f32 / 255.0 * 2.0 - 1.0,
    )
    .normalize();
    let (ex, ey, ez) = (raw.x, raw.y, raw.z);

    let cases = [
        ("identity", (false, false, false), [ex, ey, ez]),
        ("flip_h", (true, false, false), [-ex, ey, ez]),
        ("flip_v", (false, true, false), [ex, -ey, ez]),
        ("rot_180", (true, true, false), [-ex, -ey, ez]),
        ("flip_d", (false, false, true), [-ey, -ex, ez]),
        ("rot_90_cw", (true, false, true), [ey, -ex, ez]),
        ("rot_90_ccw", (false, true, true), [-ey, ex, ez]),
        ("flip_anti_d", (true, true, true), [ey, ex, ez]),
    ];
    let cells: Vec<TileCell2D> = cases
        .iter()
        .map(|&(_, (h, v, d), _)| TileCell2D::transformed(0, h, v, d))
        .collect();
    let normals = render_support::render_lit_normals_scene(&gpu, cells, Some(texel));
    for ((label, _, expected), actual) in cases.iter().zip(normals.iter()) {
        for c in 0..3 {
            assert!(
                (actual[c] - expected[c]).abs() < 0.02,
                "adapter={adapter}: {label} normal mismatch: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

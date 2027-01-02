use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, FilterMode, Rect, RectInt, Vector2, Vector2Int};
use acacia_ecs::World;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::GpuTextureId;
use acacia_loader::Handle;
use acacia_render::sort_key::decode_depth;
use acacia_render2d::{
    Camera2D, IsometricProjection, IsometricSort, PixelsPerUnit, ScreenSize, SpriteNormalMapBindings, TextureAtlas,
    YSort,
};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use glam::{UVec2, Vec2};

use super::support::{bounds, cell, entity, make_atlas, make_tilemap_in, make_tileset};
use super::{TilemapFramePrepCache, TilemapPreparedFrame, TilemapSortMode, build_tilemap_draw_slices, prepare_tilemap};
use crate::frame_prep::prepare_tilemap_frame_system;
use crate::tile_data::{TileCell2D, TileData2D};
use crate::tilemap::{Tilemap2D, TilemapProjection};
use crate::tileset::{TileDef2D, Tileset2D};

fn assert_depth_near(key: u128, expected: f32) {
    let actual = decode_depth(key);
    assert!(
        (actual - expected).abs() < 1e-4,
        "expected depth {expected}, got {actual}"
    );
}

#[test]
fn unsorted_mode_emits_no_draw_slices() {
    let tilemap = make_tilemap_in(bounds(0, 0, 2, 2), vec![cell(0); 4], 0, 0);
    let tileset = make_tileset(UVec2::splat(16));
    let atlas = make_atlas(64, 64);
    let collected = prepare_tilemap(
        entity(),
        &tilemap,
        &tileset,
        &atlas,
        0,
        Vec2::ZERO,
        16.0,
        Rect::from_min_max(Vector2::splat(-10.0), Vector2::splat(10.0)),
    )
    .unwrap();
    assert!(
        build_tilemap_draw_slices(
            &tilemap,
            &collected.info,
            SortLayer::new(0),
            SortOrder::new(0),
            0,
            TilemapSortMode::None
        )
        .is_empty()
    );
}

#[test]
fn orthogonal_ysort_slices_non_empty_rows_with_exact_world_y_depth() {
    // 3 columns x 4 rows starting at cell (-1, -2), origin (10, 20), tile_world_size (2, 4).
    // Row gy=1 is all empty and must be skipped.
    let mut cells = vec![TileCell2D::EMPTY; 12];
    cells[0] = cell(0); // ly=0 (cell y=-2), centre_y = 20 + (-2 + 0.5) * 4 = 14.0
    cells[2 * 3 + 1] = cell(1); // ly=2 (cell y=0), centre_y = 20 + (0 + 0.5) * 4 = 22.0
    cells[3 * 3 + 2] = cell(2); // ly=3 (cell y=1), centre_y = 20 + (1 + 0.5) * 4 = 26.0
    let tilemap = make_tilemap_in(bounds(-1, -2, 3, 4), cells, 1, 3);
    let tileset = make_tileset(UVec2::new(32, 64));
    let atlas = make_atlas(64, 64);
    let collected = prepare_tilemap(
        entity(),
        &tilemap,
        &tileset,
        &atlas,
        2,
        Vec2::new(10.0, 20.0),
        16.0,
        Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0)),
    )
    .unwrap();

    let slices = build_tilemap_draw_slices(
        &tilemap,
        &collected.info,
        tilemap.sort_layer(),
        tilemap.sort_order(),
        2,
        TilemapSortMode::YSort,
    );
    assert_eq!(slices.len(), 3, "empty row ly=1 must be skipped");
    assert_eq!(slices[0].vertex_range, 0..18);
    assert_depth_near(slices[0].sort_key, -14.0);
    assert_eq!(slices[1].vertex_range, 36..54);
    assert_depth_near(slices[1].sort_key, -22.0);
    assert_eq!(slices[2].vertex_range, 54..72);
    assert_depth_near(slices[2].sort_key, -26.0);
    // North row (ly=3, y=26) sorts before south row (ly=0, y=14).
    assert!(slices[2].sort_key < slices[1].sort_key);
    assert!(slices[1].sort_key < slices[0].sort_key);
}

#[test]
fn isometric_ysort_slices_diagonals_matching_shader_order() {
    // 3x2 isometric grid: diagonals have lengths 1, 2, 2, 1 (total 6 cells).
    // Leave diagonal 1 ((1,0) and (0,1)) empty to verify skipping.
    let mut cells = vec![TileCell2D::EMPTY; 6];
    cells[0] = cell(0); // (0,0) -> d=0
    cells[2] = cell(1); // (2,0) -> d=2
    cells[5] = cell(2); // (2,1) -> d=3
    let tilemap = make_tilemap_in(bounds(0, 0, 3, 2), cells, 0, 0).with_projection(TilemapProjection::Isometric);
    let tileset = make_tileset(UVec2::new(32, 16));
    let atlas = make_atlas(64, 64);
    let collected = prepare_tilemap(
        entity(),
        &tilemap,
        &tileset,
        &atlas,
        0,
        Vec2::new(0.0, 10.0),
        16.0,
        Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0)),
    )
    .unwrap();

    let slices = build_tilemap_draw_slices(
        &tilemap,
        &collected.info,
        SortLayer::new(0),
        SortOrder::new(0),
        0,
        TilemapSortMode::YSort,
    );
    assert_eq!(slices.len(), 3, "empty diagonal d=1 must be skipped");
    // d=0: tiles [0..1), centre_y = 10.0 - 0 * 0.5 = 10.0
    assert_eq!(slices[0].vertex_range, 0..6);
    assert_depth_near(slices[0].sort_key, -10.0);
    // d=2: tiles [3..5), centre_y = 10.0 - 2 * 0.5 = 9.0
    assert_eq!(slices[1].vertex_range, 18..30);
    assert_depth_near(slices[1].sort_key, -9.0);
    // d=3: tiles [5..6), centre_y = 10.0 - 3 * 0.5 = 8.5
    assert_eq!(slices[2].vertex_range, 30..36);
    assert_depth_near(slices[2].sort_key, -8.5);
    assert!(slices[0].sort_key < slices[1].sort_key);
    assert!(slices[1].sort_key < slices[2].sort_key);
}

#[test]
fn staggered_and_hexagonal_ysort_slices_rows_and_half_rows() {
    // Staggered-X with 4 columns x 2 rows, StaggerIndex::Odd (columns 0,2 unshifted; 1,3 shifted).
    // Row 0 has both unshifted (col 0) and shifted (col 1) occupied.
    // Row 1 has only shifted (col 3) occupied -> unshifted half-row skipped.
    let mut cells = vec![TileCell2D::EMPTY; 8];
    cells[0] = cell(0); // (0,0) unshifted
    cells[1] = cell(1); // (1,0) shifted
    cells[4 + 3] = cell(2); // (3,1) shifted
    let tilemap = make_tilemap_in(bounds(0, 0, 4, 2), cells, 0, 0)
        .with_projection(TilemapProjection::Staggered)
        .with_stagger_axis(TilemapStaggerAxis::X)
        .with_stagger_index(TilemapStaggerIndex::Odd);
    let tileset = make_tileset(UVec2::new(16, 32));
    let atlas = make_atlas(64, 64);
    let collected = prepare_tilemap(
        entity(),
        &tilemap,
        &tileset,
        &atlas,
        0,
        Vec2::ZERO,
        16.0,
        Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0)),
    )
    .unwrap();

    let slices = build_tilemap_draw_slices(
        &tilemap,
        &collected.info,
        SortLayer::new(0),
        SortOrder::new(0),
        0,
        TilemapSortMode::YSort,
    );
    assert_eq!(slices.len(), 3);
    // Row 0 unshifted: tile_index [0..2), centre_y = 0.0
    assert_eq!(slices[0].vertex_range, 0..12);
    assert_depth_near(slices[0].sort_key, 0.0);
    // Row 0 shifted: tile_index [2..4), centre_y = -0.5 * 2.0 = -1.0 -> depth +1.0
    assert_eq!(slices[1].vertex_range, 12..24);
    assert_depth_near(slices[1].sort_key, 1.0);
    // Row 1 shifted only: tile_index [6..8), centre_y = -(1.0 + 0.5) * 2.0 = -3.0 -> depth +3.0
    assert_eq!(slices[2].vertex_range, 36..48);
    assert_depth_near(slices[2].sort_key, 3.0);

    // Hexagonal-Y with hex_side_length = 16, tile_size = (32, 32), ppu = 16 -> th = 2.0, hex_side = 1.0.
    // Row step = (2.0 + 1.0) * 0.5 = 1.5.
    let hex_map = make_tilemap_in(bounds(0, 0, 2, 2), vec![cell(0), cell(0), cell(0), cell(0)], 0, 0)
        .with_projection(TilemapProjection::Hexagonal)
        .with_stagger_axis(TilemapStaggerAxis::Y)
        .with_hex_side_length(16);
    let hex_tileset = make_tileset(UVec2::splat(32));
    let hex_collected = prepare_tilemap(
        entity(),
        &hex_map,
        &hex_tileset,
        &atlas,
        0,
        Vec2::ZERO,
        16.0,
        Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0)),
    )
    .unwrap();
    let hex_slices = build_tilemap_draw_slices(
        &hex_map,
        &hex_collected.info,
        SortLayer::new(0),
        SortOrder::new(0),
        0,
        TilemapSortMode::YSort,
    );
    assert_eq!(hex_slices.len(), 2);
    assert_eq!(hex_slices[0].vertex_range, 0..12);
    assert_depth_near(hex_slices[0].sort_key, 0.0);
    assert_eq!(hex_slices[1].vertex_range, 12..24);
    assert_depth_near(hex_slices[1].sort_key, 1.5);
}

#[test]
fn isometric_sort_uses_vertical_bands_when_axis_x_is_zero_and_per_cell_otherwise() {
    let tilemap =
        make_tilemap_in(bounds(0, 0, 2, 2), vec![cell(0); 4], 0, 0).with_projection(TilemapProjection::Isometric);
    let tileset = make_tileset(UVec2::new(32, 16));
    let atlas = make_atlas(64, 64);
    let collected = prepare_tilemap(
        entity(),
        &tilemap,
        &tileset,
        &atlas,
        0,
        Vec2::ZERO,
        16.0,
        Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0)),
    )
    .unwrap();

    // Vertical projection (90 deg -> axis = (0, 1)): 3 diagonal bands.
    let vertical_mode = TilemapSortMode::isometric(IsometricProjection::from_angle_degrees(90.0));
    let band_slices = build_tilemap_draw_slices(
        &tilemap,
        &collected.info,
        SortLayer::new(0),
        SortOrder::new(0),
        0,
        vertical_mode,
    );
    assert_eq!(band_slices.len(), 3);

    // Default projection (axis = (1, 1)): cells along d=1 have x=+1 and x=-1, so 4 per-cell slices.
    let diag_mode = TilemapSortMode::isometric(IsometricProjection::default());
    let cell_slices = build_tilemap_draw_slices(
        &tilemap,
        &collected.info,
        SortLayer::new(0),
        SortOrder::new(0),
        0,
        diag_mode,
    );
    assert_eq!(cell_slices.len(), 4);
    // (0,0) centre (0, 0) -> depth 0
    assert_depth_near(cell_slices[0].sort_key, 0.0);
    // (1,0) centre (+1, -0.5) -> depth -(1 - 0.5) = -0.5
    assert_depth_near(cell_slices[1].sort_key, -0.5);
    // (0,1) centre (-1, -0.5) -> depth -(-1 - 0.5) = +1.5
    assert_depth_near(cell_slices[2].sort_key, 1.5);
    // (1,1) centre (0, -1) -> depth +1.0
    assert_depth_near(cell_slices[3].sort_key, 1.0);
}

#[test]
fn frame_prep_cache_refreshes_on_sort_marker_filter_mode_and_normal_binding_changes() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");
    world.insert_resource(ScreenSize::new(200, 200));
    world.insert_resource(PixelsPerUnit::new(16.0));
    world.insert_resource(TilemapFramePrepCache::new());

    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, WorldTransform2D::default());

    let atlas_handle = Handle::<TextureAtlas>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&atlas_handle);
    acacia_loader::engine::handle_set_loaded(
        &atlas_handle,
        acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
            width: 32,
            height: 32,
            filter_mode: FilterMode::Nearest,
            ..Default::default()
        }),
    );
    let normal_id = AssetId::new();
    let mut ts = crate::engine::tilemap2d::new_tileset_2d(
        atlas_handle.clone(),
        UVec2::splat(16),
        vec![TileDef2D::from_rect(Rect::from_min_max(
            Vector2::ZERO,
            Vector2::splat(16.0),
        ))],
    );
    crate::engine::tilemap2d::tileset_2d_set_normal_atlas(&mut ts, Some(Handle::new(normal_id)));
    let tileset_handle = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset_handle);
    acacia_loader::engine::handle_set_loaded(&tileset_handle, ts);

    let tilemap_entity = world.spawn();
    world.add_component(
        tilemap_entity,
        Tilemap2D::default()
            .with_tileset_handle(tileset_handle)
            .with_tile_data_handle(Handle::new(AssetId::new()))
            .with_cells(
                TileData2D::new(RectInt::new(Vector2Int::ZERO, Vector2Int::new(2, 2)), vec![cell(0); 4]).unwrap(),
            ),
    );
    world.add_component(tilemap_entity, WorldTransform2D::default());

    prepare_tilemap_frame_system(&mut world);
    {
        let prepared = &world.resource::<TilemapPreparedFrame>().tilemaps[0];
        assert_eq!(prepared.atlas_filter_mode, FilterMode::Nearest);
        assert_eq!(prepared.normal_texture, None);
        assert_eq!(prepared.sort_mode, TilemapSortMode::None);
        assert!(prepared.draw_slices.is_empty());
    }

    // Add YSort -> slices appear immediately.
    world.add_component(tilemap_entity, YSort);
    prepare_tilemap_frame_system(&mut world);
    {
        let prepared = &world.resource::<TilemapPreparedFrame>().tilemaps[0];
        assert_eq!(prepared.sort_mode, TilemapSortMode::YSort);
        assert_eq!(prepared.draw_slices.len(), 2);
    }

    // Both YSort and IsometricSort -> prefers YSort.
    world.add_component(tilemap_entity, IsometricSort);
    prepare_tilemap_frame_system(&mut world);
    assert_eq!(
        world.resource::<TilemapPreparedFrame>().tilemaps[0].sort_mode,
        TilemapSortMode::YSort
    );

    // Remove YSort -> switches to IsometricSort.
    world.remove_component::<YSort>(tilemap_entity);
    prepare_tilemap_frame_system(&mut world);
    {
        let prepared = &world.resource::<TilemapPreparedFrame>().tilemaps[0];
        assert_eq!(
            prepared.sort_mode,
            TilemapSortMode::isometric(IsometricProjection::default())
        );
        // Cells (1,0) and (0,1) are adjacent in row-major order and share depth -2.0,
        // so they coalesce into one slice: (0,0) -> 0..6, (1,0)+(0,1) -> 6..18, (1,1) -> 18..24.
        assert_eq!(prepared.draw_slices.len(), 3);
        assert_eq!(prepared.draw_slices[0].vertex_range, 0..6);
        assert_eq!(prepared.draw_slices[1].vertex_range, 6..18);
        assert_eq!(prepared.draw_slices[2].vertex_range, 18..24);
    }

    // Reload atlas with FilterMode::Linear and publish normal map binding.
    acacia_loader::engine::handle_reload_with(
        &atlas_handle,
        acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
            width: 32,
            height: 32,
            filter_mode: FilterMode::Linear,
            ..Default::default()
        }),
    );
    let mut normals = SpriteNormalMapBindings::new();
    normals.insert(normal_id, GpuTextureId::PLACEHOLDER);
    world.insert_resource(normals);
    prepare_tilemap_frame_system(&mut world);
    {
        let prepared = &world.resource::<TilemapPreparedFrame>().tilemaps[0];
        assert_eq!(prepared.atlas_filter_mode, FilterMode::Linear);
        assert_eq!(prepared.normal_texture, Some(GpuTextureId::PLACEHOLDER));
    }
}

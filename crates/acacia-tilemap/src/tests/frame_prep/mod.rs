use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::EntityBits;
use acacia_core::{AssetId, RectInt, Vector2};
use glam::UVec2;

use crate::TileCell2D;

#[path = "support.rs"]
mod support;

use support::*;

mod bounds;
mod collect;
mod slices;
mod stagger;

#[test]
fn frame_prep_cache_reuses_tileset_lookup_tables() {
    use crate::tileset::TileDef2D;

    let tileset_asset = AssetId::new();
    let atlas = make_atlas(64, 64);
    let tileset = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::new(16, 16),
        vec![TileDef2D::from_rect(Rect::from_min_max(
            Vector2::ZERO,
            Vector2::new(16.0, 16.0),
        ))],
    );
    let mut cache = TilemapFramePrepCache::new();
    let tile_world_size = Vec2::new(1.0, 1.0);
    let uv_key = tilemap_lookup_table_key(tileset_asset, &tileset, &atlas);
    let geom_key = tilemap_geometry_table_key(tileset_asset, &tileset, tile_world_size);

    let first_uvs = cache.tile_uvs(uv_key, &tileset, &atlas);
    let first_geom = cache.tile_geom(geom_key, &tileset, tile_world_size);
    let first_overhang = cache.tile_overhang(geom_key, first_geom.as_ref(), tile_world_size);
    let second_uvs = cache.tile_uvs(uv_key, &tileset, &atlas);
    let second_geom = cache.tile_geom(geom_key, &tileset, tile_world_size);
    let second_overhang = cache.tile_overhang(geom_key, second_geom.as_ref(), tile_world_size);

    assert_eq!(first_uvs, second_uvs);
    assert_eq!(first_geom, second_geom);
    assert_eq!(first_overhang, second_overhang);
    assert_eq!(cache.tile_uvs.len(), 1);
    assert_eq!(cache.tile_geom.len(), 1);
    assert_eq!(cache.tile_overhang.len(), 1);
}

#[test]
fn prepared_cache_key_ignores_subtile_viewport_jitter() {
    let entity = acacia_core::Entity::new(7, 1);
    let tileset_asset = AssetId::new();
    let atlas_asset = AssetId::new();
    let atlas_texture = Some(GpuTextureId::PLACEHOLDER);
    let tilemap = make_tilemap(UVec2::new(16, 16), vec![cell(1); 16 * 16], 0, 0);
    let tileset = make_tileset(UVec2::new(16, 16));
    let tile_world_size = Vec2::new(1.0, 1.0);
    let tile_geom = build_tile_geom_table(&tileset, tile_world_size);
    let first_viewport = Rect::from_min_max(Vector2::new(0.05, 0.05), Vector2::new(7.05, 7.05));
    let second_viewport = Rect::from_min_max(Vector2::new(0.25, 0.25), Vector2::new(7.25, 7.25));
    let layout = GridLayout::new(GridKind::Square, tile_world_size, 0.0);
    let first_range = tilemap_visible_range(&tilemap, Vec2::ZERO, &layout, first_viewport, &tile_geom);
    let second_range = tilemap_visible_range(&tilemap, Vec2::ZERO, &layout, second_viewport, &tile_geom);

    assert_eq!(first_range, second_range);

    let first_key = tilemap_prepared_cache_key(
        entity,
        &tilemap,
        Vec2::ZERO,
        0,
        atlas_asset,
        atlas_texture,
        FilterMode::Linear,
        None,
        TilemapSortMode::None,
        TilemapLookupTableKey {
            tileset: tileset_asset,
            atlas: atlas_asset,
            atlas_size_px: [64.0f32.to_bits(), 64.0f32.to_bits()],
            tile_count: tileset.tiles.len() as u32,
            animation_step: 0,
        },
        TilemapGeometryTableKey {
            tileset: tileset_asset,
            tile_world_size: [1.0f32.to_bits(), 1.0f32.to_bits()],
            tile_count: tileset.tiles.len() as u32,
            animation_step: 0,
        },
    );
    let second_key = tilemap_prepared_cache_key(
        entity,
        &tilemap,
        Vec2::ZERO,
        0,
        atlas_asset,
        atlas_texture,
        FilterMode::Linear,
        None,
        TilemapSortMode::None,
        TilemapLookupTableKey {
            tileset: tileset_asset,
            atlas: atlas_asset,
            atlas_size_px: [64.0f32.to_bits(), 64.0f32.to_bits()],
            tile_count: tileset.tiles.len() as u32,
            animation_step: 0,
        },
        TilemapGeometryTableKey {
            tileset: tileset_asset,
            tile_world_size: [1.0f32.to_bits(), 1.0f32.to_bits()],
            tile_count: tileset.tiles.len() as u32,
            animation_step: 0,
        },
    );

    assert_eq!(first_key, second_key);
}

#[test]
fn empty_tilemap_yields_no_collected_draw() {
    let tilemap = Tilemap2D::empty(
        Handle::<Tileset2D>::new(AssetId::new()),
        Handle::new(AssetId::new()),
        RectInt::default(),
        SortLayer::new(0),
        SortOrder::new(0),
    );
    let tileset = make_tileset(UVec2::new(16, 16));
    let atlas = make_atlas(256, 256);
    let viewport = Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0));
    let result = prepare_tilemap(entity(), &tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport);
    assert!(result.is_none());
}

#[test]
fn viewport_outside_grid_yields_no_collected_draw() {
    // 4x4 grid at origin, 16px tiles, ppu=100 → tile_world_size = 0.16.
    // Grid occupies world [0, 0.64] x [0, 0.64]. Viewport far to the
    // right shouldn't intersect.
    let tilemap = make_tilemap(UVec2::new(4, 4), vec![cell(0); 16], 0, 0);
    let tileset = make_tileset(UVec2::new(16, 16));
    let atlas = make_atlas(256, 256);
    let viewport = Rect::from_min_max(Vector2::new(10.0, 0.0), Vector2::new(11.0, 1.0));
    let result = prepare_tilemap(entity(), &tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport);
    assert!(result.is_none());
}

#[test]
fn full_grid_visible_draws_the_whole_range_of_its_entity() {
    let tilemap = make_tilemap(UVec2::new(3, 2), (0..6).map(cell).collect(), 0, 0);
    let tileset = make_tileset(UVec2::new(16, 16));
    let atlas = make_atlas(256, 256);
    // Big viewport covers everything.
    let viewport = Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0));
    let result = prepare_tilemap(entity(), &tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport).unwrap();
    assert_eq!(result.entity, entity());
    assert_eq!(result.info.projection_kind, 0);
    assert_eq!(result.info.range_origin, [0, 0]);
    assert_eq!(result.info.range_size, [3, 2]);
    assert_eq!(result.info.grid_width, 3);
    assert_eq!(result.visible_cell_count(), 6);
    assert_eq!(result.occupied_cell_count(&tilemap), 6);
}

#[test]
fn empty_cells_stay_in_the_range_but_not_in_the_occupied_count() {
    let tilemap = make_tilemap(
        UVec2::new(2, 2),
        vec![cell(0), TileCell2D::EMPTY, TileCell2D::EMPTY, cell(1)],
        0,
        0,
    );
    let tileset = make_tileset(UVec2::new(16, 16));
    let atlas = make_atlas(256, 256);
    let viewport = Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0));
    let result = prepare_tilemap(entity(), &tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport).unwrap();
    assert_eq!(result.visible_cell_count(), 4);
    assert_eq!(result.occupied_cell_count(&tilemap), 2);
}

#[test]
fn partial_viewport_draws_the_subgrid_range() {
    // 4x4 grid at origin (0, 0), tile_world_size = 1 (using ppu=16,
    // tile_size_px=16). Viewport is [1, 3] x [1, 3] (world), so visible
    // cells are the half-open [1..3, 1..3] range.
    let mut tiles = vec![TileCell2D::EMPTY; 16];
    for cy in 0..4 {
        for cx in 0..4 {
            tiles[cy * 4 + cx] = cell((cy * 10 + cx) as u32);
        }
    }
    tiles[2 * 4 + 1] = TileCell2D::EMPTY;
    let tilemap = make_tilemap(UVec2::new(4, 4), tiles, 0, 0);
    let tileset = make_tileset(UVec2::new(16, 16));
    let atlas = make_atlas(256, 256);
    let viewport = Rect::from_min_max(Vector2::new(1.0, 1.0), Vector2::new(3.0, 3.0));
    let result = prepare_tilemap(entity(), &tilemap, &tileset, &atlas, 0, Vec2::ZERO, 16.0, viewport).unwrap();
    assert_eq!(result.info.range_origin, [1, 1]);
    assert_eq!(result.info.range_size, [2, 2]);
    assert_eq!(result.info.grid_width, 4);
    assert_eq!(result.visible_cell_count(), 4);
    // Cell (1, 2) is the one empty cell inside the range.
    assert_eq!(result.occupied_cell_count(&tilemap), 3);
}

#[test]
fn sort_key_carries_layer_order_atlas() {
    let tilemap = make_tilemap(UVec2::new(1, 1), vec![cell(0)], 4, -2);
    let tileset = make_tileset(UVec2::new(16, 16));
    let atlas = make_atlas(256, 256);
    let viewport = Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0));
    let result = prepare_tilemap(entity(), &tilemap, &tileset, &atlas, 9, Vec2::ZERO, 100.0, viewport).unwrap();
    let expected = acacia_render::sort_key::encode(SortLayer::new(4), false, SortOrder::new(-2), 0.0, 9, 0);
    assert_eq!(result.sort_key, expected);
    assert_eq!(result.atlas_index, 9);
}

#[test]
fn info_uniform_carries_atlas_and_tile_dimensions() {
    let tilemap = make_tilemap(UVec2::new(2, 2), vec![cell(0); 4], 0, 0);
    let tileset = make_tileset(UVec2::new(24, 32));
    let atlas = make_atlas(512, 256);
    let viewport = Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0));
    let result = prepare_tilemap(
        entity(),
        &tilemap,
        &tileset,
        &atlas,
        0,
        Vec2::new(5.0, -3.0),
        100.0,
        viewport,
    )
    .unwrap();
    assert_eq!(result.info.origin, [5.0, -3.0]);
    assert!((result.info.tile_world_size[0] - 0.24).abs() < 1e-6);
    assert!((result.info.tile_world_size[1] - 0.32).abs() < 1e-6);
    assert_eq!(result.info.atlas_size_px, [512.0, 256.0]);
    // No tile defs in the tileset → UV table is a single zero-pad entry
    // (storage buffers can't be empty) and the count reports zero so the
    // shader skips lookups. The geometry table pads identically.
    assert_eq!(result.info.tile_uv_count, 0);
    assert_eq!(result.tile_uvs.as_ref(), &[[0.0; 4]]);
    assert_eq!(result.tile_geom.as_ref(), &[[0.0; 4]]);
}

#[test]
fn build_tile_uv_table_normalises_sprite_rects_to_atlas_dimensions() {
    use crate::tileset::TileDef2D;
    use acacia_core::Rect;

    // 1024x512 atlas, one tile at rect (100, 50) - (200, 100).
    // Expected normalised UV = [100/1024, 50/512, 200/1024, 100/512].
    let atlas = make_atlas(1024, 512);
    let tileset = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::new(64, 64),
        vec![TileDef2D::from_rect(Rect::from_min_max(
            Vector2::new(100.0, 50.0),
            Vector2::new(200.0, 100.0),
        ))],
    );
    let table = build_tile_uv_table(&tileset, &atlas);
    assert_eq!(table.len(), 1);
    let entry = table[0];
    assert!((entry[0] - 100.0 / 1024.0).abs() < 1e-6);
    assert!((entry[1] - 50.0 / 512.0).abs() < 1e-6);
    assert!((entry[2] - 200.0 / 1024.0).abs() < 1e-6);
    assert!((entry[3] - 100.0 / 512.0).abs() < 1e-6);
}

#[test]
fn build_tile_uv_table_returns_single_zero_entry_for_empty_tileset() {
    let atlas = make_atlas(256, 256);
    let tileset = make_tileset(UVec2::new(16, 16));
    assert!(tileset.tiles.is_empty());
    let table = build_tile_uv_table(&tileset, &atlas);
    assert_eq!(
        table,
        vec![[0.0, 0.0, 0.0, 0.0]],
        "storage buffer must not be empty; pad to one entry"
    );
}

#[test]
fn build_tile_uv_table_handles_multiple_tiles() {
    use crate::tileset::TileDef2D;
    use acacia_core::Rect;

    // 4 tiles in a 32x32 atlas, each 16x16.
    let atlas = make_atlas(32, 32);
    let tileset = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::new(16, 16),
        vec![
            TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::new(16.0, 16.0))),
            TileDef2D::from_rect(Rect::from_min_max(Vector2::new(16.0, 0.0), Vector2::new(32.0, 16.0))),
            TileDef2D::from_rect(Rect::from_min_max(Vector2::new(0.0, 16.0), Vector2::new(16.0, 32.0))),
            TileDef2D::from_rect(Rect::from_min_max(Vector2::new(16.0, 16.0), Vector2::splat(32.0))),
        ],
    );
    let table = build_tile_uv_table(&tileset, &atlas);
    assert_eq!(table.len(), 4);
    assert_eq!(table[0], [0.0, 0.0, 0.5, 0.5]);
    assert_eq!(table[1], [0.5, 0.0, 1.0, 0.5]);
    assert_eq!(table[2], [0.0, 0.5, 0.5, 1.0]);
    assert_eq!(table[3], [0.5, 0.5, 1.0, 1.0]);
}

#[test]
fn build_tile_geom_table_centres_cell_sized_tiles_by_default() {
    use crate::tileset::TileDef2D;

    // A 16x16 rect on 16x16 cells with tile_world_size (1, 0.5): the
    // quad is exactly one cell, anchored at its centre → offset is half
    // the world size on each axis.
    let tileset = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::new(16, 16),
        vec![TileDef2D::from_rect(Rect::from_min_max(
            Vector2::ZERO,
            Vector2::splat(16.0),
        ))],
    );
    let table = build_tile_geom_table(&tileset, Vec2::new(1.0, 0.5));
    assert_eq!(table, vec![[0.5, 0.25, 1.0, 0.5]]);
}

#[test]
fn build_tile_geom_table_scales_oversized_anchored_tiles() {
    use crate::tileset::TileDef2D;

    // A 32x96 rect on 16x16 cells with tile_world_size (1, 1): pixel
    // scale is 1/16 per axis → world size (2, 6). The authored anchor
    // (16, 80) px lands at world offset (1, 5).
    let mut tall = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::new(32.0, 96.0)));
    tall.anchor = Some(Vec2::new(16.0, 80.0));
    let tileset = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::new(16, 16),
        vec![tall],
    );
    let table = build_tile_geom_table(&tileset, Vec2::new(1.0, 1.0));
    assert_eq!(table, vec![[1.0, 5.0, 2.0, 6.0]]);
}

#[test]
fn build_tile_geom_table_gives_a_tile_that_does_not_draw_no_area() {
    use crate::tileset::TileDef2D;

    let rect = Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0));
    let mut hidden = TileDef2D::from_rect(rect);
    hidden.draw = false;
    let tileset = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::new(16, 16),
        vec![hidden, TileDef2D::from_rect(rect)],
    );
    let table = build_tile_geom_table(&tileset, Vec2::new(1.0, 1.0));
    assert_eq!(table, vec![[0.0; 4], [0.5, 0.5, 1.0, 1.0]]);
}

#[test]
fn build_tile_geom_table_pads_empty_tileset() {
    let tileset = make_tileset(UVec2::new(16, 16));
    assert!(tileset.tiles.is_empty());
    let table = build_tile_geom_table(&tileset, Vec2::new(1.0, 1.0));
    assert_eq!(
        table,
        vec![[0.0; 4]],
        "storage buffer must not be empty; pad to one entry"
    );
}

#[test]
fn oversized_tile_survives_viewport_cull_above_its_cell() {
    use crate::tileset::TileDef2D;

    // One 16x48 tile on a 16x16-cell grid at ppu=16 → cell world size 1,
    // quad world size (1, 3). Anchor (8, 40) px → world offset (0.5, 2.5),
    // so the quad rises 2.0 world units above the cell's own box [0, 1].
    let mut tall = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::new(16.0, 48.0)));
    tall.anchor = Some(Vec2::new(8.0, 40.0));
    let tileset = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::new(16, 16),
        vec![tall],
    );
    let tilemap = make_tilemap(UVec2::new(1, 1), vec![cell(0)], 0, 0);
    let atlas = make_atlas(256, 256);
    // The viewport overlaps only the quad's overhang above the cell.
    let viewport = Rect::from_min_max(Vector2::new(0.0, 2.0), Vector2::new(1.0, 3.0));
    let result = prepare_tilemap(entity(), &tilemap, &tileset, &atlas, 0, Vec2::ZERO, 16.0, viewport)
        .expect("overhanging quad must keep its cell in the draw list");
    assert_eq!(result.info.range_size, [1, 1]);
    assert_eq!(result.tile_geom.as_ref(), &[[0.5, 2.5, 1.0, 3.0]]);

    // Control: a cell-sized tile with the default anchor has no overhang,
    // so the same viewport culls the tilemap entirely.
    let tileset_flat = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::new(16, 16),
        vec![TileDef2D::from_rect(Rect::from_min_max(
            Vector2::ZERO,
            Vector2::splat(16.0),
        ))],
    );
    let result = prepare_tilemap(entity(), &tilemap, &tileset_flat, &atlas, 0, Vec2::ZERO, 16.0, viewport);
    assert!(result.is_none(), "no overhang → off-viewport cell must cull");
}

#[test]
fn anchored_world_pos_formula_mirrors_shader() {
    // CPU mirror of the WGSL placement:
    // world = centre + (corner.x * w - ax, (corner.y - 1) * h + ay).
    let place = |centre: Vec2, geom: [f32; 4], corner: Vec2| -> Vec2 {
        Vec2::new(
            centre.x + corner.x * geom[2] - geom[0],
            centre.y + (corner.y - 1.0) * geom[3] + geom[1],
        )
    };
    let centre = Vec2::new(10.0, 5.0);
    // A default-anchored cell-sized tile (tw=1, th=0.5) reduces to the
    // classic centre ± half-extent quad.
    let geom = [0.5, 0.25, 1.0, 0.5];
    assert_eq!(place(centre, geom, Vec2::new(0.0, 0.0)), Vec2::new(9.5, 4.75));
    assert_eq!(place(centre, geom, Vec2::new(1.0, 1.0)), Vec2::new(10.5, 5.25));
    // A tall anchored tile: anchor 2.5 up a 3-unit quad pins the base
    // near the cell — the top rises 2.5 above the centre, the base sits
    // 0.5 below it.
    let geom = [0.5, 2.5, 1.0, 3.0];
    assert_eq!(place(centre, geom, Vec2::new(0.0, 0.0)), Vec2::new(9.5, 4.5));
    assert_eq!(place(centre, geom, Vec2::new(1.0, 1.0)), Vec2::new(10.5, 7.5));
}

fn make_iso_tilemap(size: UVec2, tiles: Vec<TileCell2D>) -> Tilemap2D {
    make_tilemap(size, tiles, 0, 0).with_projection(crate::tilemap::TilemapProjection::Isometric)
}

#[test]
fn iso_prepare_draws_the_whole_range_back_to_front_in_the_shader() {
    // The back-to-front order itself is the vertex shader's; the shader-aot
    // pixel tests hold it to the order the CPU used to pack.
    let tilemap = make_iso_tilemap(
        UVec2::new(2, 2),
        vec![cell(7), TileCell2D::EMPTY, TileCell2D::EMPTY, cell(9)],
    );
    let tileset = make_tileset(UVec2::new(16, 16));
    let atlas = make_atlas(256, 256);
    let viewport = Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0));
    let result = prepare_tilemap(entity(), &tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport).unwrap();

    assert_eq!(result.info.projection_kind, 1);
    assert_eq!(result.info.range_origin, [0, 0]);
    assert_eq!(result.info.range_size, [2, 2]);
    assert_eq!(result.visible_cell_count(), 4);
    assert_eq!(result.occupied_cell_count(&tilemap), 2);
}

#[test]
fn iso_prepare_keeps_an_all_empty_range_without_reading_its_cells() {
    let tilemap = make_iso_tilemap(UVec2::new(2, 2), vec![TileCell2D::EMPTY; 4]);
    let tileset = make_tileset(UVec2::new(16, 16));
    let atlas = make_atlas(256, 256);
    let viewport = Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0));
    let result = prepare_tilemap(entity(), &tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport).unwrap();
    assert_eq!(result.visible_cell_count(), 4);
    assert_eq!(result.occupied_cell_count(&tilemap), 0);
}

#[test]
fn iso_world_pos_formula_for_a_few_tiles() {
    // Iso centre at origin (0, 0), tile_world_size = (1, 0.5).
    // Tile (gx, gy) centre = ((gx-gy)*0.5, -(gx+gy)*0.25): rows grow
    // toward the viewer (down-screen), so cell (0, 0) is the far corner.
    let cases = [
        ((0, 0), (0.0, 0.0)),
        ((1, 0), (0.5, -0.25)),
        ((0, 1), (-0.5, -0.25)),
        ((2, 1), (0.5, -0.75)),
    ];
    let tw = 1.0_f32;
    let th = 0.5_f32;
    for ((gx, gy), (ex, ey)) in cases {
        let cx = (gx as f32 - gy as f32) * tw * 0.5;
        let cy = -(gx as f32 + gy as f32) * th * 0.5;
        assert!((cx - ex).abs() < 1e-6, "iso x for ({gx},{gy}) = {cx}, expected {ex}");
        assert!((cy - ey).abs() < 1e-6, "iso y for ({gx},{gy}) = {cy}, expected {ey}");
    }
}
#[test]
fn tilemap_visible_range_with_overhang_expands_max_bound_by_overhang() {
    let tilemap = make_tilemap(UVec2::new(1, 1), vec![cell(0)], 0, 0);
    let viewport = Rect::from_min_max(Vector2::new(-1.5, -1.5), Vector2::new(-0.5, -0.5));
    let layout = GridLayout::new(GridKind::Square, Vec2::ONE, 0.0);
    let range = tilemap_visible_range_with_overhang(&tilemap, Vec2::ZERO, &layout, viewport, Vec2::splat(2.0));

    assert_eq!(range.min_x, 0);
    assert_eq!(range.max_x, 1);
    assert_eq!(range.min_y, 0);
    assert_eq!(range.max_y, 1);
}

#[test]
fn tile_without_horizontal_overhang_culls_nearby_offscreen_viewport() {
    use crate::tileset::TileDef2D;

    let tileset = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::new(16, 16),
        vec![TileDef2D::from_rect(Rect::from_min_max(
            Vector2::ZERO,
            Vector2::splat(16.0),
        ))],
    );
    let tilemap = make_tilemap(UVec2::new(1, 1), vec![cell(0)], 0, 0);
    let atlas = make_atlas(256, 256);
    let viewport = Rect::from_min_max(Vector2::new(1.25, 0.0), Vector2::new(2.25, 1.0));
    let result = prepare_tilemap(entity(), &tilemap, &tileset, &atlas, 0, Vec2::ZERO, 16.0, viewport);
    assert!(
        result.is_none(),
        "cell-sized tile must cull a viewport beyond its right edge"
    );
}

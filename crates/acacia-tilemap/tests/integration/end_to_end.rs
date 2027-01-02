//! End-to-end integration test: drive `TilemapPlugin2D` + `TilemapRenderPlugin2D`
//! through one `App` schedule and assert the `TilemapPreparedFrame` resource
//! contains the visible tilemap with the expected sort key and the info
//! uniform carrying its visible range.
//!
//! Pure-CPU path; no `GpuDevice` required. GPU rasterisation is covered
//! separately by `tests/pixel_snapshot.rs`.

use acacia_app::{App, SortLayer, SortOrder};
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, FilterMode, RectInt, Vector2, Vector2Int};
use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
use acacia_loader::Handle;
use acacia_render::AcaciaRenderer;
use acacia_render2d::{Camera2D, DEFAULT_PIXELS_PER_UNIT, PixelsPerUnit, ScreenSize, SpritePlugin, TextureAtlas};
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use acacia_tilemap::{
    CollectedTilemap, TileCell2D, TileData2D, Tilemap2D, TilemapInfo, TilemapPlugin2D, TilemapPreparedFrame,
    TilemapRenderPlugin2D, TilemapSortMode, TilemapUploadKeys, Tileset2D,
};
use glam::{IVec2, UVec2, Vec2};

fn loaded_tileset_handle(atlas_id: AssetId, tile_size: UVec2) -> (Handle<Tileset2D>, AssetId) {
    let atlas_handle = Handle::<TextureAtlas>::new(atlas_id);
    acacia_loader::engine::handle_set_loading(&atlas_handle);
    acacia_loader::engine::handle_set_loaded(
        &atlas_handle,
        acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
            width: 64,
            height: 64,
            ..Default::default()
        }),
    );

    let tileset_id = AssetId::new();
    let tileset_handle = Handle::<Tileset2D>::new(tileset_id);
    acacia_loader::engine::handle_set_loading(&tileset_handle);
    acacia_loader::engine::handle_set_loaded(
        &tileset_handle,
        acacia_tilemap::engine::tilemap2d::new_tileset_2d(atlas_handle, tile_size, Vec::new()),
    );
    (tileset_handle, tileset_id)
}

fn loaded_tile_data_handle(tiles: Vec<TileCell2D>) -> Handle<TileData2D> {
    let handle = Handle::<TileData2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        TileData2D::new(RectInt::new(Vector2Int::ZERO, IVec2::splat(2).to_script()), tiles).unwrap(),
    );
    handle
}

#[test]
fn tilemap_plugins_drive_a_visible_tilemap_through_one_frame() {
    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_resource(ScreenSize::new(256, 256));
    app.add_resource(PixelsPerUnit::new(DEFAULT_PIXELS_PER_UNIT));
    app.add_plugin(SpritePlugin);
    app.add_plugin(TilemapPlugin2D);
    app.add_plugin(TilemapRenderPlugin2D);

    // Active camera at origin.
    let camera_entity = app.world.spawn();
    app.world.add_component(camera_entity, Camera2D::default());
    app.world.add_component(camera_entity, Transform2D::default());
    app.world.add_component(camera_entity, WorldTransform2D::default());

    // One tilemap layer at origin with a fully-populated 2x2 grid.
    let atlas_id = AssetId::new();
    let (tileset, tileset_id) = loaded_tileset_handle(atlas_id, UVec2::new(16, 16));
    let cells: Vec<TileCell2D> = (0..4).map(TileCell2D::new).collect();
    let tile_data = loaded_tile_data_handle(cells.clone());
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(tile_data)
        .with_sort_layer(SortLayer::new(1))
        .with_sort_order(SortOrder::new(5));

    let entity = app.world.spawn();
    app.world.add_component(entity, tilemap);
    app.world.add_component(entity, Transform2D::default());
    app.world.add_component(entity, WorldTransform2D::default());

    app.run_once();

    // After one frame, hydration must have populated the tile grid from the
    // loaded TileData2D asset.
    let hydrated = app
        .world
        .get_component::<Tilemap2D>(entity)
        .expect("tilemap component remains attached");
    assert_eq!(hydrated.tiles(), cells);

    // And the prepare system must have published a sorted PreparedFrame with
    // the visible tilemap, correct sort key, and visible range.
    let frame = app
        .world
        .get_resource::<TilemapPreparedFrame>()
        .expect("prepared frame resource is installed by the plugin");
    assert_eq!(frame.tilemaps.len(), 1);
    let prepared = &frame.tilemaps[0];

    // Sort key encoding: layer=1, opaque, order=5, atlas_index=0.
    let expected_sort = acacia_render::sort_key::encode(SortLayer::new(1), false, SortOrder::new(5), 0.0, 0, 0);
    assert_eq!(prepared.sort_key, expected_sort);

    // The draw covers the full 2x2 grid (camera covers it all) and reads
    // this entity's cells, every one of them occupied.
    assert_eq!(prepared.entity, entity);
    assert_eq!(prepared.info.grid_width, 2);
    assert_eq!(prepared.visible_cell_count(), 4);
    assert_eq!(prepared.occupied_cell_count(&hydrated), 4);

    // Info uniform carries world origin (0, 0) and 16-px / 100-ppu tile size.
    assert_eq!(prepared.info.origin, [0.0, 0.0]);
    assert!((prepared.info.tile_world_size[0] - 0.16).abs() < 1e-6);
    assert_eq!(prepared.info.range_origin, [0, 0]);
    assert_eq!(prepared.info.range_size, [2, 2]);

    // `atlas_asset` carries the underlying atlas id (not the tileset id) so
    // the render feature can bind the right texture without an extra lookup.
    assert_eq!(prepared.atlas_asset, atlas_id);
    assert_ne!(
        prepared.atlas_asset, tileset_id,
        "atlas_asset must be the atlas id, not the tileset id"
    );
}

#[test]
fn prepared_frame_excludes_tilemaps_whose_viewport_does_not_intersect() {
    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_resource(ScreenSize::new(32, 32));
    app.add_resource(PixelsPerUnit::new(DEFAULT_PIXELS_PER_UNIT));
    app.add_plugin(SpritePlugin);
    app.add_plugin(TilemapPlugin2D);
    app.add_plugin(TilemapRenderPlugin2D);

    let camera = app.world.spawn();
    app.world.add_component(camera, Camera2D::default());
    app.world.add_component(camera, Transform2D::default());
    app.world.add_component(camera, WorldTransform2D::default());

    // Place the tilemap far outside the camera viewport. With a 32x32 screen,
    // ppu 100, zoom 1, the half-extents are (0.16, 0.16) world units. A
    // tilemap origin at (100, 100) is unambiguously outside.
    let (tileset, _) = loaded_tileset_handle(AssetId::new(), UVec2::new(16, 16));
    let tile_data = loaded_tile_data_handle(vec![TileCell2D::new(0); 4]);
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(tile_data);

    let entity = app.world.spawn();
    app.world.add_component(entity, tilemap);
    app.world.add_component(
        entity,
        Transform2D::identity().with_local_position(Vector2::new(100.0, 100.0)),
    );
    app.world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::new(100.0, 100.0), 0.0, glam::Vec2::ONE),
    );

    app.run_once();

    let frame = app
        .world
        .get_resource::<TilemapPreparedFrame>()
        .expect("prepared frame");
    assert!(
        frame.is_empty(),
        "out-of-viewport tilemap should drop out of the draw list, got {} entries",
        frame.len()
    );
}

#[test]
fn prepared_frame_is_cleared_when_no_camera_is_active() {
    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_resource(ScreenSize::new(256, 256));
    app.add_resource(PixelsPerUnit::new(DEFAULT_PIXELS_PER_UNIT));
    app.add_plugin(SpritePlugin);
    app.add_plugin(TilemapPlugin2D);
    app.add_plugin(TilemapRenderPlugin2D);

    // Pre-populate the prepared frame with a sentinel entry so the post-run
    // assertion proves the clear path actually fired (rather than the
    // resource defaulting to empty and the system never touching it).
    let stale_handle = Handle::<Tileset2D>::new(AssetId::new());
    let stale_info = TilemapInfo::default();
    let stale_tileset_id = stale_handle.id();
    let stale_atlas_id = AssetId::new();
    let stale_entity = app.world.spawn();
    app.world
        .get_resource_mut::<TilemapPreparedFrame>()
        .unwrap()
        .tilemaps
        .push(CollectedTilemap {
            entity: stale_entity,
            sort_key: 0,
            info: stale_info,
            tile_uvs: Vec::new().into(),
            tile_geom: Vec::new().into(),
            upload_keys: TilemapUploadKeys::from_info(&stale_info, stale_tileset_id, stale_atlas_id, 0),
            atlas_asset: stale_atlas_id,
            atlas_texture: None,
            atlas_filter_mode: FilterMode::Linear,
            normal_texture: None,
            sort_mode: TilemapSortMode::None,
            draw_slices: Vec::new(),
            atlas_index: 0,
            tileset: stale_handle,
        });

    // Spawn a tilemap but no Camera2D — the prep system must clear the
    // frame and not panic.
    let (tileset, _) = loaded_tileset_handle(AssetId::new(), UVec2::new(16, 16));
    let tile_data = loaded_tile_data_handle(vec![TileCell2D::new(0); 4]);
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(tile_data);

    let entity = app.world.spawn();
    app.world.add_component(entity, tilemap);
    app.world.add_component(entity, Transform2D::default());
    app.world.add_component(entity, WorldTransform2D::default());

    app.run_once();

    let frame = app
        .world
        .get_resource::<TilemapPreparedFrame>()
        .expect("prepared frame");
    assert!(
        frame.is_empty(),
        "no-camera path must clear the prepared frame, sentinel still present"
    );
}

#[test]
fn prepared_frame_is_sorted_across_multiple_tilemaps() {
    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_resource(ScreenSize::new(256, 256));
    app.add_resource(PixelsPerUnit::new(DEFAULT_PIXELS_PER_UNIT));
    app.add_plugin(SpritePlugin);
    app.add_plugin(TilemapPlugin2D);
    app.add_plugin(TilemapRenderPlugin2D);

    let camera = app.world.spawn();
    app.world.add_component(camera, Camera2D::default());
    app.world.add_component(camera, Transform2D::default());
    app.world.add_component(camera, WorldTransform2D::default());

    // Spawn the foreground (higher sort_layer) tilemap FIRST. If the prep
    // system forgot to call `sort_unstable_by_key`, the prepared frame
    // would preserve insertion order with foreground before background.
    let (ts_fg, _) = loaded_tileset_handle(AssetId::new(), UVec2::new(16, 16));
    let td_fg = loaded_tile_data_handle(vec![TileCell2D::new(0); 4]);
    let fg_tilemap = Tilemap2D::default()
        .with_tileset_handle(ts_fg)
        .with_tile_data_handle(td_fg)
        .with_sort_layer(SortLayer::new(5));
    let fg_entity = app.world.spawn();
    app.world.add_component(fg_entity, fg_tilemap);
    app.world.add_component(fg_entity, Transform2D::default());
    app.world.add_component(fg_entity, WorldTransform2D::default());

    let (ts_bg, _) = loaded_tileset_handle(AssetId::new(), UVec2::new(16, 16));
    let td_bg = loaded_tile_data_handle(vec![TileCell2D::new(0); 4]);
    let bg_tilemap = Tilemap2D::default()
        .with_tileset_handle(ts_bg)
        .with_tile_data_handle(td_bg)
        .with_sort_layer(SortLayer::new(1));
    let bg_entity = app.world.spawn();
    app.world.add_component(bg_entity, bg_tilemap);
    app.world.add_component(bg_entity, Transform2D::default());
    app.world.add_component(bg_entity, WorldTransform2D::default());

    app.run_once();

    let frame = app
        .world
        .get_resource::<TilemapPreparedFrame>()
        .expect("prepared frame");
    assert_eq!(frame.tilemaps.len(), 2);
    assert!(
        frame.tilemaps[0].sort_key < frame.tilemaps[1].sort_key,
        "lower sort_layer must come first; got keys {} then {}",
        frame.tilemaps[0].sort_key,
        frame.tilemaps[1].sort_key
    );
    // The background tilemap (sort_layer=1) must end up at index 0 even
    // though the foreground (sort_layer=5) was spawned first.
    assert_eq!(
        acacia_render::sort_key::decode_layer(frame.tilemaps[0].sort_key),
        SortLayer::new(1)
    );
    assert_eq!(
        acacia_render::sort_key::decode_layer(frame.tilemaps[1].sort_key),
        SortLayer::new(5)
    );
}

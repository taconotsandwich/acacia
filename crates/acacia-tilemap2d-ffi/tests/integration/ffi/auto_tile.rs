use acacia_core::{AssetId, Color, Rect, RectInt, Vector2, Vector2Int};
use acacia_ffi_abi::Out;
use acacia_loader::Handle;
use acacia_render2d::TextureAtlas;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::{acacia_entity_create, acacia_entity_destroy};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_ffi::test_support::Slot;
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use acacia_tilemap::{TileCell2D, TileData2D, TileDef2D, Tilemap2D, Tileset2D};
use acacia_tilemap_core::engine::AutoTileFfiError;
use acacia_tilemap_core::{AutoTile, AutoTileMode, AutoTileSet, AutoTileTerrain, AutoTileTransforms};
use acacia_tilemap2d_ffi::{
    acacia_tilemap2d_erase_auto_tile, acacia_tilemap2d_erase_auto_tiles, acacia_tilemap2d_get_auto_tile_seed,
    acacia_tilemap2d_set_auto_tile, acacia_tilemap2d_set_auto_tile_seed, acacia_tilemap2d_set_auto_tiles,
    acacia_tilemap2d_set_tile,
};
use glam::UVec2;

use super::{cell_at, reset_dispatch_state, setup_world, spawn_tilemap, spawn_tilemap_in, tile_at, tinted_cell_at};

fn wall_def(sides: [Option<u8>; 4]) -> TileDef2D {
    let mut peering = [None; 8];
    peering[..4].copy_from_slice(&sides);
    TileDef2D {
        sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        anchor: None,
        collision: None,
        navigation: None,
        occluder: None,
        properties: Default::default(),
        animation: Vec::new(),
        auto_tile: Some(AutoTile {
            set: 0,
            terrain: Some(0),
            peering,
            above: None,
            below: None,
            weight: 1.0,
        }),
        scene: None,
        draw: true,
    }
}

/// 2D wall tileset with Sides mode:
/// - 0: isolated wall
/// - 1: E-connected endcap (rotatable to N/W/S)
/// - 2: E+W straight (rotatable to N+S)
/// - 3: non-auto-tile prop
///
/// Set 0 also defines terrain 1 ("EmptyTerrain") with no tiles, for `NoTile` tests.
fn wall_tileset_handle() -> (Handle<Tileset2D>, std::sync::Arc<Tileset2D>) {
    let atlas = Handle::<TextureAtlas>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&atlas);
    acacia_loader::engine::handle_set_loaded(
        &atlas,
        acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
            width: 64,
            height: 64,
            ..Default::default()
        }),
    );
    let defs = vec![
        wall_def([None, None, None, None]),
        wall_def([Some(0), None, None, None]),
        wall_def([Some(0), None, Some(0), None]),
        TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0))),
    ];
    let sets = vec![AutoTileSet {
        name: "Walls".into(),
        mode: AutoTileMode::Sides,
        terrains: vec![
            AutoTileTerrain {
                name: "Wall".into(),
                color: Color::WHITE,
            },
            AutoTileTerrain {
                name: "Missing".into(),
                color: Color::RED,
            },
        ],
        transforms: AutoTileTransforms {
            rotate: true,
            prefer_untransformed: true,
            ..Default::default()
        },
    }];
    let tileset =
        acacia_tilemap::engine::tilemap2d::new_tileset_2d_with_auto_tiles(atlas, UVec2::new(16, 16), defs, sets)
            .expect("valid wall tileset");
    let handle = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, tileset);
    let arc = handle.get().expect("loaded");
    (handle, arc)
}

#[test]
fn auto_tile_seed_reads_writes_and_overlays_during_deferred_dispatch() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let (tileset, _) = wall_tileset_handle();
        let entity = spawn_tilemap(tileset, UVec2::new(2, 2), vec![TileCell2D::EMPTY; 4]);
        let e = acacia_core::Entity::from(entity);

        let mut seed = Slot::new(u64::MAX);
        assert_eq!(acacia_tilemap2d_get_auto_tile_seed(entity, seed.out()), StatusCode::Ok);
        assert_eq!(seed.get(), 0);
        assert_eq!(
            acacia_tilemap2d_get_auto_tile_seed(entity, Out::null()),
            StatusCode::InvalidArgument
        );

        assert_eq!(acacia_tilemap2d_set_auto_tile_seed(entity, 42), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_get_auto_tile_seed(entity, seed.out()), StatusCode::Ok);
        assert_eq!(seed.get(), 42);

        enter_deferred();
        begin_script_overlay();
        assert_eq!(acacia_tilemap2d_set_auto_tile_seed(entity, 9001), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_get_auto_tile_seed(entity, seed.out()), StatusCode::Ok);
        assert_eq!(seed.get(), 9001);
        scope.with_mut(|w| {
            assert_eq!(w.get_component::<Tilemap2D>(e).unwrap().auto_tile_seed(), 42);
        });
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        assert_eq!(acacia_tilemap2d_get_auto_tile_seed(entity, seed.out()), StatusCode::Ok);
        assert_eq!(seed.get(), 9001);
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

#[test]
fn auto_tile_immediate_paint_batch_erase_matches_rust_api_and_preserves_tint() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let (tileset_handle, tileset) = wall_tileset_handle();
        let entity = spawn_tilemap(tileset_handle.clone(), UVec2::new(4, 2), vec![TileCell2D::EMPTY; 8]);
        let e = acacia_core::Entity::from(entity);

        let mut rust_map = Tilemap2D::default()
            .with_tileset_handle(tileset_handle)
            .with_tile_data_handle(Handle::new(AssetId::new()))
            .with_cells(
                TileData2D::new(
                    RectInt::new(Vector2Int::ZERO, Vector2Int::new(4, 2)),
                    vec![TileCell2D::EMPTY; 8],
                )
                .unwrap(),
            )
            .with_sort_layer(acacia_app::SortLayer::new(0))
            .with_sort_order(acacia_app::SortOrder::new(0));

        // Seed tint on (1, 0) and place a non-auto-tile prop at (3, 0).
        assert_eq!(acacia_tilemap2d_set_tile(entity, 1, 0, 0, 0, 7), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_set_tile(entity, 3, 0, 3, 0, 0), StatusCode::Ok);
        rust_map
            .set_tile(Vector2Int::new(1, 0), TileCell2D::new(0).with_tint(7))
            .unwrap();
        rust_map.set_tile(Vector2Int::new(3, 0), TileCell2D::new(3)).unwrap();

        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap2d_set_auto_tile(entity, 0, 0, 0, 0, err.out()),
            StatusCode::Ok
        );
        assert_eq!(err.get(), AutoTileFfiError::None as u8);
        rust_map.set_auto_tile(Vector2Int::new(0, 0), 0, 0, &tileset).unwrap();

        // Batch paint (2, 0) and (1, 0) -> 3-cell horizontal wall; tint on (1, 0) stays 7.
        let batch = [2i32, 0, 1, 0];
        let mut err = Slot::new(0xFFu8);
        // SAFETY: `batch` holds 2 readable `(x, y)` pairs.
        let status = unsafe { acacia_tilemap2d_set_auto_tiles(entity, batch.as_ptr(), 2, 0, 0, err.out()) };
        assert_eq!((status, err.get()), (StatusCode::Ok, AutoTileFfiError::None as u8));
        rust_map
            .set_auto_tiles(&[Vector2Int::new(2, 0), Vector2Int::new(1, 0)], 0, 0, &tileset)
            .unwrap();

        assert_eq!(
            tinted_cell_at(entity, 1, 0),
            (2, 0, 7),
            "middle of 3-cell wall picks E+W straight tile while preserving tint 7"
        );

        // Erase middle cell (1, 0) plus non-set prop (3, 0) and empty (0, 1): prop stays intact!
        let erase_batch = [1i32, 0, 3, 0, 0, 1];
        let mut err = Slot::new(0xFFu8);
        // SAFETY: `erase_batch` holds 3 readable `(x, y)` pairs.
        let status = unsafe { acacia_tilemap2d_erase_auto_tiles(entity, erase_batch.as_ptr(), 3, 0, err.out()) };
        assert_eq!((status, err.get()), (StatusCode::Ok, AutoTileFfiError::None as u8));
        rust_map
            .erase_auto_tiles(
                &[Vector2Int::new(1, 0), Vector2Int::new(3, 0), Vector2Int::new(0, 1)],
                0,
                &tileset,
            )
            .unwrap();

        assert_eq!(tile_at(entity, 3, 0), 3, "non-set tile must remain untouched");
        assert_eq!(tile_at(entity, 1, 0), -1);
        assert_eq!(
            tile_at(entity, 0, 0),
            0,
            "remaining neighbor collapses to isolated wall"
        );
        assert_eq!(
            tile_at(entity, 2, 0),
            0,
            "remaining neighbor collapses to isolated wall"
        );

        scope.with_mut(|w| {
            let live = w.get_component::<Tilemap2D>(e).unwrap();
            for y in 0..2 {
                for x in 0..4 {
                    assert_eq!(
                        live.get_tile(Vector2Int::new(x, y)),
                        rust_map.get_tile(Vector2Int::new(x, y))
                    );
                }
            }
        });
    })
    .expect("no world is bound");
}

#[test]
fn auto_tile_error_codes_distinguish_set_terrain_no_tile_overflow_and_unloaded() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let (tileset, _) = wall_tileset_handle();
        let entity = spawn_tilemap_in(
            tileset,
            RectInt::new(Vector2Int::ZERO, Vector2Int::new(2, 2)),
            vec![TileCell2D::EMPTY; 4],
        );

        // Null out_error refused first.
        assert_eq!(
            acacia_tilemap2d_set_auto_tile(entity, 0, 0, 0, 0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_error: null pointer");

        // Set out of range -> code 1, status InvalidArgument.
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap2d_set_auto_tile(entity, 0, 0, 5, 0, err.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(err.get(), AutoTileFfiError::SetOutOfRange as u8);

        // Terrain out of range -> code 2, status InvalidArgument.
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap2d_set_auto_tile(entity, 0, 0, 0, 9, err.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(err.get(), AutoTileFfiError::TerrainOutOfRange as u8);

        // Terrain 1 has no fitting tile -> code 3 (NoTile), status InvalidArgument.
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap2d_set_auto_tile(entity, 0, 0, 0, 1, err.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(err.get(), AutoTileFfiError::NoTile as u8);

        // Batch whose last cell overflows bounds changes ZERO cells -> code 4 (BoundsOverflow).
        let overflowing = [0i32, 0, i32::MAX, 0];
        let mut err = Slot::new(0xFFu8);
        // SAFETY: `overflowing` holds 2 readable `(x, y)` pairs.
        let status = unsafe { acacia_tilemap2d_set_auto_tiles(entity, overflowing.as_ptr(), 2, 0, 0, err.out()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(err.get(), AutoTileFfiError::BoundsOverflow as u8);
        assert_eq!(
            tile_at(entity, 0, 0),
            -1,
            "failed batch must leave every cell unchanged"
        );

        // Invalid cells pointer keeps out_error = 0 (written before anything else can fail).
        let mut err = Slot::new(0xFFu8);
        // SAFETY: null pointer with non-zero count is rejected before dereferencing.
        let status = unsafe { acacia_tilemap2d_set_auto_tiles(entity, std::ptr::null(), 1, 0, 0, err.out()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(err.get(), AutoTileFfiError::None as u8);

        // Missing component and dead entity keep out_error = 0 and return their own StatusCode.
        let bare = acacia_entity_create();
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap2d_erase_auto_tile(bare, 0, 0, 0, err.out()),
            StatusCode::ComponentNotFound
        );
        assert_eq!(err.get(), AutoTileFfiError::None as u8);
        assert_eq!(acacia_entity_destroy(bare), StatusCode::Ok);
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap2d_set_auto_tile(bare, 0, 0, 0, 0, err.out()),
            StatusCode::EntityDead
        );
        assert_eq!(err.get(), AutoTileFfiError::None as u8);

        // Unloaded tileset -> StatusCode::NotReady + AutoTileFfiError::TilesetNotLoaded.
        let unloaded = Handle::<Tileset2D>::new(AssetId::new());
        let unloaded_entity = spawn_tilemap(unloaded, UVec2::new(1, 1), vec![TileCell2D::EMPTY]);
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap2d_set_auto_tile(unloaded_entity, 0, 0, 0, 0, err.out()),
            StatusCode::NotReady
        );
        assert_eq!(err.get(), AutoTileFfiError::TilesetNotLoaded as u8);
    })
    .expect("no world is bound");
}

#[test]
fn auto_tile_deferred_get_tile_sees_solved_cells_and_two_scripts_reconcile_on_flush() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let (tileset, _) = wall_tileset_handle();
        let entity = spawn_tilemap(tileset, UVec2::new(3, 1), vec![TileCell2D::EMPTY; 3]);
        let e = acacia_core::Entity::from(entity);

        // Script 1 paints (0, 0) then checks GetTile immediately in the same tick.
        enter_deferred();
        begin_script_overlay();
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap2d_set_auto_tile(entity, 0, 0, 0, 0, err.out()),
            StatusCode::Ok
        );
        assert_eq!(err.get(), AutoTileFfiError::None as u8);
        assert_eq!(
            tile_at(entity, 0, 0),
            0,
            "script 1 sees its own isolated wall immediately"
        );
        // Live world is untouched until flush.
        scope.with_mut(|w| {
            assert_eq!(
                w.get_component::<Tilemap2D>(e).unwrap().get_tile(Vector2Int::ZERO),
                TileCell2D::EMPTY
            );
        });
        // Invalid call during deferred dispatch fails immediately with zero overlay mutation.
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap2d_set_auto_tile(entity, i32::MAX, 0, 0, 0, err.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(err.get(), AutoTileFfiError::BoundsOverflow as u8);
        end_script_overlay();

        // Script 2 in the SAME tick paints neighboring cell (1, 0) in its own overlay scope.
        begin_script_overlay();
        assert_eq!(
            tile_at(entity, 0, 0),
            -1,
            "script 2 does not see script 1's un-flushed overlay"
        );
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap2d_set_auto_tile(entity, 1, 0, 0, 0, err.out()),
            StatusCode::Ok
        );
        assert_eq!(err.get(), AutoTileFfiError::None as u8);
        assert_eq!(tile_at(entity, 1, 0), 0, "script 2 sees its own pending write");
        end_script_overlay();

        // Flush both commands: (0, 0) and (1, 0) reconcile into connected East/West endcaps!
        exit_deferred();
        scope.with_mut(flush_core_commands);

        assert_eq!(cell_at(entity, 0, 0), (1, 0), "(0, 0) connects East");
        assert_eq!(cell_at(entity, 1, 0), (1, 3), "(1, 0) connects West (180-deg H+V flip)");

        // Same script painting a neighbor sees BOTH the painted cell and re-solved neighbor in-tick.
        enter_deferred();
        begin_script_overlay();
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap2d_set_auto_tile(entity, 2, 0, 0, 0, err.out()),
            StatusCode::Ok
        );
        assert_eq!(err.get(), AutoTileFfiError::None as u8);
        assert_eq!(
            tile_at(entity, 1, 0),
            2,
            "neighbor (1, 0) re-solves to E+W straight in overlay"
        );
        assert_eq!(cell_at(entity, 2, 0), (1, 3), "painted (2, 0) connects West in overlay");
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        assert_eq!(cell_at(entity, 0, 0), (1, 0));
        assert_eq!(tile_at(entity, 1, 0), 2);
        assert_eq!(cell_at(entity, 2, 0), (1, 3));
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

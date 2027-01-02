use acacia_core::{AssetId, Color, Vector3Int};
use acacia_ffi_abi::Out;
use acacia_loader::Handle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::{acacia_entity_create, acacia_entity_destroy};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_ffi::test_support::Slot;
use acacia_tilemap_core::engine::AutoTileFfiError;
use acacia_tilemap_core::{AutoTile, AutoTileMode, AutoTileSet, AutoTileTerrain, AutoTileTransforms};
use acacia_tilemap3d::engine::Tilemap3DHandles;
use acacia_tilemap3d::{CellOrientation, TileCell3D, TileCollision3D, TileDef3D, Tilemap3D, Tileset3D};
use acacia_tilemap3d_ffi::{
    acacia_tilemap3d_erase_auto_tile, acacia_tilemap3d_erase_auto_tiles, acacia_tilemap3d_get_auto_tile_seed,
    acacia_tilemap3d_set_auto_tile, acacia_tilemap3d_set_auto_tile_seed, acacia_tilemap3d_set_auto_tiles,
};

use super::{live, reset_dispatch_state, set_tile, setup_world, spawn_tilemap, tile_at, tile_def};

fn auto_tile_def(id: u32, terrain: u8, sides: [Option<u8>; 4], above: Option<u8>, below: Option<u8>) -> TileDef3D {
    let mut def = tile_def(id, TileCollision3D::None);
    let mut peering = [None; 8];
    peering[..4].copy_from_slice(&sides);
    def.auto_tile = Some(AutoTile {
        set: 0,
        terrain: Some(terrain),
        peering,
        above,
        below,
        weight: 1.0,
    });
    def
}

/// 3D wall/floor tileset:
/// - 0: isolated wall (terrain 0)
/// - 1: +X-connected wall endcap (terrain 0, rotatable about +Y)
/// - 2: wall sitting directly on top of floor (`below = Some(1)`)
/// - 3: floor with nothing above (`terrain = 1`)
/// - 4: floor with wall above (`terrain = 1, above = Some(0)`)
/// - 5: plain non-auto-tile prop
///
/// Terrain 2 has no tile, for `NoTile` tests.
fn tileset_3d_handle() -> (Handle<Tileset3D>, std::sync::Arc<Tileset3D>) {
    let tiles = vec![
        auto_tile_def(0, 0, [None, None, None, None], None, None),
        auto_tile_def(1, 0, [Some(0), None, None, None], None, None),
        auto_tile_def(2, 0, [None, None, None, None], None, Some(1)),
        auto_tile_def(3, 1, [None, None, None, None], None, None),
        auto_tile_def(4, 1, [None, None, None, None], Some(0), None),
        tile_def(5, TileCollision3D::None),
    ];
    let sets = vec![AutoTileSet {
        name: "Structure".into(),
        mode: AutoTileMode::Sides,
        terrains: vec![
            AutoTileTerrain {
                name: "Wall".into(),
                color: Color::WHITE,
            },
            AutoTileTerrain {
                name: "Floor".into(),
                color: Color::GREEN,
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
    let tileset = acacia_tilemap3d::engine::new_tileset_3d_with_auto_tiles(tiles, sets).expect("valid 3D tileset");
    let handle = Handle::<Tileset3D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, tileset);
    let arc = handle.get().expect("loaded");
    (handle, arc)
}

#[test]
fn ffi_auto_tile_seed_reads_writes_and_overlays_during_deferred_dispatch() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let (tileset, _) = tileset_3d_handle();
        let entity = spawn_tilemap(tileset, &[]);

        let mut seed = Slot::new(u64::MAX);
        assert_eq!(acacia_tilemap3d_get_auto_tile_seed(entity, seed.out()), StatusCode::Ok);
        assert_eq!(seed.get(), 0);
        assert_eq!(
            acacia_tilemap3d_get_auto_tile_seed(entity, Out::null()),
            StatusCode::InvalidArgument
        );

        assert_eq!(acacia_tilemap3d_set_auto_tile_seed(entity, 123), StatusCode::Ok);
        assert_eq!(acacia_tilemap3d_get_auto_tile_seed(entity, seed.out()), StatusCode::Ok);
        assert_eq!(seed.get(), 123);

        enter_deferred();
        begin_script_overlay();
        assert_eq!(acacia_tilemap3d_set_auto_tile_seed(entity, 456), StatusCode::Ok);
        assert_eq!(acacia_tilemap3d_get_auto_tile_seed(entity, seed.out()), StatusCode::Ok);
        assert_eq!(seed.get(), 456);
        scope.with_mut(|w| assert_eq!(live(w, entity, Tilemap3D::auto_tile_seed), 123));
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        assert_eq!(acacia_tilemap3d_get_auto_tile_seed(entity, seed.out()), StatusCode::Ok);
        assert_eq!(seed.get(), 456);
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

#[test]
fn ffi_auto_tile_immediate_vertical_and_rotation_matches_rust_api() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let (tileset_handle, tileset) = tileset_3d_handle();
        let entity = spawn_tilemap(tileset_handle.clone(), &[]);

        let mut rust_map = Tilemap3D::new();
        rust_map.set_tileset_handle(tileset_handle);

        // Place plain prop at (3, 0, 0).
        assert_eq!(set_tile(entity, Vector3Int::new(3, 0, 0), 5, 0), StatusCode::Ok);
        rust_map
            .set_tile(Vector3Int::new(3, 0, 0), TileCell3D::new(5, CellOrientation::IDENTITY))
            .unwrap();

        // Paint floor at (0, 0, 0), then wall above at (0, 1, 0): Case 6 vertical peering!
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap3d_set_auto_tile(entity, 0, 0, 0, 0, 1, err.out()),
            StatusCode::Ok
        );
        assert_eq!(err.get(), AutoTileFfiError::None as u8);
        rust_map
            .set_auto_tile(Vector3Int::new(0, 0, 0), 0, 1, &tileset)
            .unwrap();

        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap3d_set_auto_tile(entity, 0, 1, 0, 0, 0, err.out()),
            StatusCode::Ok
        );
        assert_eq!(err.get(), AutoTileFfiError::None as u8);
        rust_map
            .set_auto_tile(Vector3Int::new(0, 1, 0), 0, 0, &tileset)
            .unwrap();

        assert_eq!(tile_at(entity, Vector3Int::new(0, 0, 0)), (4, 0));
        assert_eq!(tile_at(entity, Vector3Int::new(0, 1, 0)), (2, 0));

        // Batch paint two connected walls at (1, 0, 0) and (2, 0, 0) -> +X and -X (rotated 180).
        let batch = [1i32, 0, 0, 2, 0, 0];
        let mut err = Slot::new(0xFFu8);
        // SAFETY: `batch` holds 2 readable `(x, y, z)` triples.
        let status = unsafe { acacia_tilemap3d_set_auto_tiles(entity, batch.as_ptr(), 2, 0, 0, err.out()) };
        assert_eq!((status, err.get()), (StatusCode::Ok, AutoTileFfiError::None as u8));
        rust_map
            .set_auto_tiles(&[Vector3Int::new(1, 0, 0), Vector3Int::new(2, 0, 0)], 0, 0, &tileset)
            .unwrap();
        assert_eq!(tile_at(entity, Vector3Int::new(1, 0, 0)), (1, 0));
        assert_eq!(tile_at(entity, Vector3Int::new(2, 0, 0)), (1, 2));

        // Erase (0, 1, 0) + non-set prop (3, 0, 0): floor reverts to tile 3, prop stays tile 5.
        let erase = [0i32, 1, 0, 3, 0, 0];
        let mut err = Slot::new(0xFFu8);
        // SAFETY: `erase` holds 2 readable `(x, y, z)` triples.
        let status = unsafe { acacia_tilemap3d_erase_auto_tiles(entity, erase.as_ptr(), 2, 0, err.out()) };
        assert_eq!((status, err.get()), (StatusCode::Ok, AutoTileFfiError::None as u8));
        rust_map
            .erase_auto_tiles(&[Vector3Int::new(0, 1, 0), Vector3Int::new(3, 0, 0)], 0, &tileset)
            .unwrap();

        assert_eq!(tile_at(entity, Vector3Int::new(0, 0, 0)), (3, 0));
        assert_eq!(tile_at(entity, Vector3Int::new(0, 1, 0)), (-1, 0));
        assert_eq!(tile_at(entity, Vector3Int::new(3, 0, 0)), (5, 0));

        scope.with_mut(|w| {
            live(w, entity, |t| {
                for x in 0..4 {
                    for y in 0..2 {
                        let cell = Vector3Int::new(x, y, 0);
                        assert_eq!(t.get_tile(cell), rust_map.get_tile(cell));
                    }
                }
            });
        });
    })
    .expect("no world is bound");
}

#[test]
fn ffi_auto_tile_error_codes_distinguish_set_terrain_no_tile_overflow_and_unloaded() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let (tileset, _) = tileset_3d_handle();
        let entity = spawn_tilemap(
            tileset,
            &[(Vector3Int::ZERO, TileCell3D::new(5, CellOrientation::IDENTITY))],
        );

        assert_eq!(
            acacia_tilemap3d_set_auto_tile(entity, 0, 0, 0, 0, 0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_error: null pointer");

        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap3d_set_auto_tile(entity, 0, 0, 0, 7, 0, err.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(err.get(), AutoTileFfiError::SetOutOfRange as u8);

        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap3d_set_auto_tile(entity, 0, 0, 0, 0, 9, err.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(err.get(), AutoTileFfiError::TerrainOutOfRange as u8);

        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap3d_set_auto_tile(entity, 0, 0, 0, 0, 2, err.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!(err.get(), AutoTileFfiError::NoTile as u8);

        // Batch whose last cell overflows bounds leaves every cell unchanged.
        let overflowing = [1i32, 0, 0, i32::MAX, 0, 0];
        let mut err = Slot::new(0xFFu8);
        // SAFETY: `overflowing` holds 2 readable `(x, y, z)` triples.
        let status = unsafe { acacia_tilemap3d_set_auto_tiles(entity, overflowing.as_ptr(), 2, 0, 0, err.out()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(err.get(), AutoTileFfiError::BoundsOverflow as u8);
        assert_eq!(tile_at(entity, Vector3Int::new(1, 0, 0)), (-1, 0));

        // Bad pointer keeps out_error = 0.
        let mut err = Slot::new(0xFFu8);
        // SAFETY: null pointer with positive count refused before dereferencing.
        let status = unsafe { acacia_tilemap3d_set_auto_tiles(entity, std::ptr::null(), 1, 0, 0, err.out()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(err.get(), AutoTileFfiError::None as u8);

        // Missing component and dead entity keep out_error = 0.
        let bare = acacia_entity_create();
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap3d_erase_auto_tile(bare, 0, 0, 0, 0, err.out()),
            StatusCode::ComponentNotFound
        );
        assert_eq!(err.get(), AutoTileFfiError::None as u8);
        assert_eq!(acacia_entity_destroy(bare), StatusCode::Ok);
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap3d_set_auto_tile(bare, 0, 0, 0, 0, 0, err.out()),
            StatusCode::EntityDead
        );
        assert_eq!(err.get(), AutoTileFfiError::None as u8);

        // Unloaded tileset -> StatusCode::NotReady + TilesetNotLoaded.
        let unloaded = Handle::<Tileset3D>::new(AssetId::new());
        let unloaded_entity = spawn_tilemap(unloaded, &[]);
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap3d_set_auto_tile(unloaded_entity, 0, 0, 0, 0, 0, err.out()),
            StatusCode::NotReady
        );
        assert_eq!(err.get(), AutoTileFfiError::TilesetNotLoaded as u8);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_auto_tile_deferred_get_tile_sees_solved_cells_and_two_scripts_reconcile_on_flush() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let (tileset, _) = tileset_3d_handle();
        let entity = spawn_tilemap(tileset, &[]);

        enter_deferred();
        begin_script_overlay();
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap3d_set_auto_tile(entity, 0, 0, 0, 0, 0, err.out()),
            StatusCode::Ok
        );
        assert_eq!(err.get(), AutoTileFfiError::None as u8);
        assert_eq!(
            tile_at(entity, Vector3Int::ZERO),
            (0, 0),
            "script 1 sees its pending wall"
        );
        scope.with_mut(|w| assert_eq!(live(w, entity, |t| t.get_tile(Vector3Int::ZERO)), TileCell3D::EMPTY));
        end_script_overlay();

        // Script 2 in the SAME tick paints neighboring (1, 0, 0).
        begin_script_overlay();
        assert_eq!(tile_at(entity, Vector3Int::ZERO), (-1, 0));
        let mut err = Slot::new(0xFFu8);
        assert_eq!(
            acacia_tilemap3d_set_auto_tile(entity, 1, 0, 0, 0, 0, err.out()),
            StatusCode::Ok
        );
        assert_eq!(err.get(), AutoTileFfiError::None as u8);
        assert_eq!(tile_at(entity, Vector3Int::new(1, 0, 0)), (0, 0));
        end_script_overlay();

        // Flush: both cells reconcile into connected +X and -X endcaps!
        exit_deferred();
        scope.with_mut(flush_core_commands);

        assert_eq!(tile_at(entity, Vector3Int::ZERO), (1, 0));
        assert_eq!(tile_at(entity, Vector3Int::new(1, 0, 0)), (1, 2));
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

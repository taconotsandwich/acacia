//! The cell bounds over FFI: reading them, growing them by setting a tile
//! outside them, resizing and compressing them, immediately and deferred.

use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_tilemap::ffi::{acacia_tilemap_compress_bounds, acacia_tilemap_resize_bounds};

use super::*;

#[test]
fn set_tile_outside_the_bounds_grows_them() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![solid_def(), open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::ONE, vec![TileCell::new(1)]);

        assert_eq!(acacia_tilemap_set_tile(entity, -2, 3, 0), StatusCode::Ok);

        assert_eq!(cell_bounds(entity), (-2, 0, 3, 4));
        assert_eq!(tile_at(entity, -2, 3), 0);
        assert_eq!(tile_at(entity, 0, 0), 1);
        assert_eq!(tile_at(entity, -1, 1), -1);

        // Clearing a cell outside the bounds leaves them alone.
        assert_eq!(acacia_tilemap_set_tile(entity, 9, 9, -1), StatusCode::Ok);
        assert_eq!(cell_bounds(entity), (-2, 0, 3, 4));
    })
    .expect("no world is bound");
}

#[test]
fn growth_past_i32_is_refused_and_leaves_the_bounds_alone() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(2, 2), vec![TileCell::EMPTY; 4]);

        assert_eq!(
            acacia_tilemap_set_tile(entity, i32::MAX, 0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            peek_last_error(),
            "cell (2147483647, 0) is too far from tilemap bounds RectInt(0, 0, 2, 2) to grow them"
        );
        assert_eq!(cell_bounds(entity), (0, 0, 2, 2));
    })
    .expect("no world is bound");
}

#[test]
fn resize_bounds_keeps_the_overlap_and_drops_the_rest() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(
            tileset,
            UVec2::new(2, 2),
            vec![
                TileCell::new(0),
                TileCell::EMPTY,
                TileCell::EMPTY,
                TileCell::new(0),
            ],
        );

        assert_eq!(
            acacia_tilemap_resize_bounds(entity, 1, 1, 2, 3),
            StatusCode::Ok
        );

        assert_eq!(cell_bounds(entity), (1, 1, 2, 3));
        assert_eq!(tile_at(entity, 1, 1), 0);
        assert_eq!(tile_at(entity, 0, 0), -1);

        // Empty bounds hold nothing.
        assert_eq!(
            acacia_tilemap_resize_bounds(entity, 4, 4, 0, 0),
            StatusCode::Ok
        );
        assert_eq!(cell_bounds(entity), (4, 4, 0, 0));
        assert_eq!(tile_at(entity, 1, 1), -1);
    })
    .expect("no world is bound");
}

#[test]
fn resize_bounds_rejects_bounds_it_cannot_hold() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::ONE, vec![TileCell::new(0)]);

        for (x, y, width, height) in [(0, 0, -1, 1), (0, 0, 1, -1), (i32::MAX, 0, 1, 1)] {
            assert_eq!(
                acacia_tilemap_resize_bounds(entity, x, y, width, height),
                StatusCode::InvalidArgument,
                "({x}, {y}, {width}, {height})"
            );
        }
        assert_eq!(cell_bounds(entity), (0, 0, 1, 1));

        let bare = acacia_entity_create();
        assert_eq!(
            acacia_tilemap_resize_bounds(bare, 0, 0, 1, 1),
            StatusCode::ComponentNotFound
        );

        let (mut x, mut y, mut width) = (0, 0, 0);
        assert_eq!(
            unsafe {
                acacia_tilemap_get_cell_bounds(
                    entity,
                    &mut x,
                    &mut y,
                    &mut width,
                    std::ptr::null_mut(),
                )
            },
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn deferred_growth_and_resize_land_at_the_flush() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::ONE, vec![TileCell::new(0)]);
        let e = acacia_core::Entity::from(entity);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(acacia_tilemap_set_tile(entity, 3, 0, 0), StatusCode::Ok);
        // The script reads its own pending tile; the bounds read stays committed.
        assert_eq!(tile_at(entity, 3, 0), 0);
        assert_eq!(cell_bounds(entity), (0, 0, 1, 1));

        assert_eq!(
            acacia_tilemap_resize_bounds(entity, 2, 0, 2, 1),
            StatusCode::Ok
        );
        assert_eq!(cell_bounds(entity), (0, 0, 1, 1));

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        // The writes apply in call order: growth to (0, 0, 4, 1), then the
        // resize to (2, 0, 2, 1), which keeps the new tile and drops (0, 0).
        scope.with_mut(|world| {
            let live = world
                .get_component::<Tilemap2D>(e)
                .expect("tilemap present");
            assert_eq!(live.cell_bounds(), rect(2, 0, 2, 1));
            assert_eq!(live.get_tile(IVec2::new(3, 0)), TileCell::new(0));
            assert_eq!(live.get_tile(IVec2::new(0, 0)), TileCell::EMPTY);
            drop(live);
        });
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

#[test]
fn compress_bounds_shrinks_to_the_tiles_now_and_at_the_flush() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(3, 3), vec![TileCell::EMPTY; 9]);
        let e = acacia_core::Entity::from(entity);
        assert_eq!(acacia_tilemap_set_tile(entity, 1, 2, 0), StatusCode::Ok);

        assert_eq!(acacia_tilemap_compress_bounds(entity), StatusCode::Ok);
        assert_eq!(cell_bounds(entity), (1, 2, 1, 1));
        assert_eq!(tile_at(entity, 1, 2), 0);

        let bare = acacia_entity_create();
        assert_eq!(
            acacia_tilemap_compress_bounds(bare),
            StatusCode::ComponentNotFound
        );

        enter_deferred();
        begin_script_overlay();

        assert_eq!(acacia_tilemap_set_tile(entity, -1, 2, 0), StatusCode::Ok);
        assert_eq!(acacia_tilemap_set_tile(entity, 1, 2, -1), StatusCode::Ok);
        assert_eq!(acacia_tilemap_compress_bounds(entity), StatusCode::Ok);
        assert_eq!(cell_bounds(entity), (1, 2, 1, 1));

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        // The compress runs after the script's writes: growth to (-1, 2, 3, 1)
        // and the clear of (1, 2) leave only (-1, 2) holding a tile.
        scope.with_mut(|world| {
            let live = world
                .get_component::<Tilemap2D>(e)
                .expect("tilemap present");
            assert_eq!(live.cell_bounds(), rect(-1, 2, 1, 1));
            assert_eq!(live.get_tile(IVec2::new(-1, 2)), TileCell::new(0));
            drop(live);
        });
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

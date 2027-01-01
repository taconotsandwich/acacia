use super::*;
use acacia_core::engine::ToGlam;
use acacia_tilemap::engine::tilemap2d::tilemap_2d_revision;
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use acacia_tilemap2d_ffi::{
    acacia_tilemap2d_get_hex_side_length, acacia_tilemap2d_get_stagger_axis, acacia_tilemap2d_get_stagger_index,
    acacia_tilemap2d_local_to_tile, acacia_tilemap2d_neighbors, acacia_tilemap2d_set_hex_side_length,
    acacia_tilemap2d_set_projection, acacia_tilemap2d_set_stagger_axis, acacia_tilemap2d_set_stagger_index,
    acacia_tilemap2d_tile_to_local,
};

fn edit(entity: FfiEntity, change: impl FnOnce(&mut Tilemap2D)) {
    with_world_mut(|w| {
        let mut tilemap = w
            .get_component_mut::<Tilemap2D>(acacia_core::Entity::from(entity))
            .expect("tilemap present");
        change(&mut tilemap);
    });
}

/// `read` of the live `Tilemap2D`, past any pending script write.
fn live<T>(entity: FfiEntity, read: impl FnOnce(&Tilemap2D) -> T) -> T {
    with_world_mut(|w| {
        let tilemap = w
            .get_component::<Tilemap2D>(acacia_core::Entity::from(entity))
            .expect("tilemap present");
        read(&tilemap)
    })
    .expect("a world is bound")
}

fn read_u8(call: impl FnOnce(Out<'_, u8>) -> StatusCode) -> u8 {
    let mut value = Slot::new(u8::MAX);
    assert_eq!(call(value.out()), StatusCode::Ok);
    value.get()
}

fn hex_side_length(entity: FfiEntity) -> u32 {
    let mut side = Slot::new(u32::MAX);
    assert_eq!(acacia_tilemap2d_get_hex_side_length(entity, side.out()), StatusCode::Ok);
    side.get()
}

/// The layout codes the getters report: projection, stagger axis, stagger
/// index and hex side length.
type LayoutCodes = (u8, u8, u8, u32);

/// One layout write: the setting it names, the export call and the codes
/// read back after it.
type LayoutWrite = (&'static str, fn(FfiEntity) -> StatusCode, LayoutCodes);

fn layout_codes(entity: FfiEntity) -> LayoutCodes {
    (
        read_u8(|out| acacia_tilemap2d_get_projection(entity, out)),
        read_u8(|out| acacia_tilemap2d_get_stagger_axis(entity, out)),
        read_u8(|out| acacia_tilemap2d_get_stagger_index(entity, out)),
        hex_side_length(entity),
    )
}

/// The layout the live `Tilemap2D` holds.
fn live_layout(entity: FfiEntity) -> (TilemapProjection, TilemapStaggerAxis, TilemapStaggerIndex, u32) {
    live(entity, |tilemap| {
        (
            tilemap.projection(),
            tilemap.stagger_axis(),
            tilemap.stagger_index(),
            tilemap.hex_side_length(),
        )
    })
}

fn world_centre(entity: FfiEntity, x: i32, y: i32) -> Vec2 {
    let mut centre = Slot::new(FfiVec2 { x: 0.0, y: 0.0 });
    assert_eq!(
        acacia_tilemap2d_tile_to_world(entity, x, y, centre.out()),
        StatusCode::Ok
    );
    Vec2::new(centre.get().x, centre.get().y)
}

#[test]
fn every_layout_setter_moves_the_live_tilemap_and_refuses_unknown_codes() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(32, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(2, 2), vec![TileCell2D::EMPTY; 4]);
        with_world_mut(|w| {
            let transform = acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, Vec2::ONE);
            w.add_component(acacia_core::Entity::from(entity), transform);
        });
        assert_eq!(layout_codes(entity), (0, 0, 0, 0));

        let writes: [LayoutWrite; 5] = [
            ("projection", |e| acacia_tilemap2d_set_projection(e, 3), (3, 0, 0, 0)),
            (
                "hex side length",
                |e| acacia_tilemap2d_set_hex_side_length(e, 8),
                (3, 0, 0, 8),
            ),
            (
                "stagger index",
                |e| acacia_tilemap2d_set_stagger_index(e, 1),
                (3, 0, 1, 8),
            ),
            (
                "stagger axis",
                |e| acacia_tilemap2d_set_stagger_axis(e, 1),
                (3, 1, 1, 8),
            ),
            ("projection", |e| acacia_tilemap2d_set_projection(e, 2), (2, 1, 1, 8)),
        ];
        for (setting, write, codes) in writes {
            let revision = live(entity, tilemap_2d_revision);
            let centre = world_centre(entity, 1, 1);
            assert_eq!(write(entity), StatusCode::Ok, "{setting}");
            assert_eq!(layout_codes(entity), codes, "{setting}");
            assert!(
                live(entity, tilemap_2d_revision) > revision,
                "{setting} marks the tilemap changed"
            );
            assert_ne!(world_centre(entity, 1, 1), centre, "{setting} moves cell (1, 1)");
        }
        assert_eq!(
            live_layout(entity),
            (
                TilemapProjection::Staggered,
                TilemapStaggerAxis::X,
                TilemapStaggerIndex::Even,
                8
            )
        );

        let revision = live(entity, tilemap_2d_revision);
        assert_eq!(acacia_tilemap2d_set_projection(entity, 4), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "projection 4 is not below 4");
        assert_eq!(
            acacia_tilemap2d_set_stagger_axis(entity, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "stagger axis 2 is not below 2");
        assert_eq!(
            acacia_tilemap2d_set_stagger_index(entity, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "stagger index 2 is not below 2");
        assert_eq!(layout_codes(entity), (2, 1, 1, 8));
        assert_eq!(
            live(entity, tilemap_2d_revision),
            revision,
            "a refused code changes nothing"
        );

        let bare = acacia_entity_create();
        assert_eq!(acacia_tilemap2d_set_projection(bare, 1), StatusCode::ComponentNotFound);
        assert_eq!(
            acacia_tilemap2d_set_stagger_axis(bare, 1),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_tilemap2d_set_stagger_index(bare, 1),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_tilemap2d_set_hex_side_length(bare, 1),
            StatusCode::ComponentNotFound
        );
    })
    .expect("no world is bound");
}

#[test]
fn deferred_layout_writes_read_back_and_land_at_the_flush() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(2, 2), vec![TileCell2D::EMPTY; 4]);
        let revision = live(entity, tilemap_2d_revision);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(acacia_tilemap2d_set_projection(entity, 3), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_set_stagger_axis(entity, 1), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_set_stagger_index(entity, 1), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_set_hex_side_length(entity, 6), StatusCode::Ok);
        // A refusal still comes at call time.
        assert_eq!(acacia_tilemap2d_set_projection(entity, 9), StatusCode::InvalidArgument);

        // The calling script reads its own pending writes...
        assert_eq!(layout_codes(entity), (3, 1, 1, 6));
        // ...while the live component is untouched until the flush.
        assert_eq!(
            live_layout(entity),
            (
                TilemapProjection::Orthogonal,
                TilemapStaggerAxis::Y,
                TilemapStaggerIndex::Odd,
                0
            )
        );
        assert_eq!(live(entity, tilemap_2d_revision), revision);

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        assert_eq!(
            live_layout(entity),
            (
                TilemapProjection::Hexagonal,
                TilemapStaggerAxis::X,
                TilemapStaggerIndex::Even,
                6
            )
        );
        assert!(live(entity, tilemap_2d_revision) > revision);
        assert_eq!(layout_codes(entity), (3, 1, 1, 6));
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

#[test]
fn local_conversions_follow_the_tilemaps_cell_math_without_its_pose() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let handle = loaded_tileset_handle(UVec2::new(64, 32), vec![open_def()]);
        let tileset = handle.get().expect("the tileset is loaded");
        let entity = spawn_tilemap(handle, UVec2::new(4, 4), vec![TileCell2D::EMPTY; 16]);
        with_world_mut(|w| {
            let transform = acacia_ecs::engine::world_transform_2d(Vec2::new(3.0, -1.5), 0.0, Vec2::ONE);
            w.add_component(acacia_core::Entity::from(entity), transform);
        });
        edit(entity, |tilemap| {
            tilemap.set_projection(TilemapProjection::Hexagonal);
            tilemap.set_hex_side_length(12);
        });
        for (cx, cy) in [(0, 0), (3, 1), (-2, 4)] {
            let mut centre = Slot::new(FfiVec2 {
                x: f32::NAN,
                y: f32::NAN,
            });
            assert_eq!(
                acacia_tilemap2d_tile_to_local(entity, cx, cy, centre.out()),
                StatusCode::Ok
            );
            let local = Vec2::new(centre.get().x, centre.get().y);
            let expected = live(entity, |tilemap| {
                tilemap.tile_to_local(Vector2Int::new(cx, cy), &tileset, 100.0)
            });
            assert_eq!(local, expected.to_glam());
            assert!((world_centre(entity, cx, cy) - local).abs_diff_eq(Vec2::new(3.0, -1.5), 1e-6));

            let [mut out_x, mut out_y] = [Slot::new(i32::MIN), Slot::new(i32::MIN)];
            assert_eq!(
                acacia_tilemap2d_local_to_tile(entity, centre.get(), out_x.out(), out_y.out()),
                StatusCode::Ok
            );
            assert_eq!((out_x.get(), out_y.get()), (cx, cy));
        }

        let [mut out_x, mut out_y] = [Slot::new(i32::MIN), Slot::new(i32::MIN)];
        let nowhere = FfiVec2 { x: f32::NAN, y: 0.0 };
        assert_eq!(
            acacia_tilemap2d_local_to_tile(entity, nowhere, out_x.out(), out_y.out()),
            StatusCode::InvalidArgument
        );
        assert_eq!((out_x.get(), out_y.get()), (i32::MIN, i32::MIN));
        assert_eq!(
            acacia_tilemap2d_tile_to_local(entity, 0, 0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_local_position: null pointer");
    })
    .expect("no world is bound");
}

/// The neighbours the export lists for `(x, y)`, read into room for `capacity`.
fn neighbors(entity: FfiEntity, x: i32, y: i32, capacity: usize) -> (i32, Vec<IVec2>) {
    let mut cells = vec![i32::MIN; capacity * 2];
    let mut count = Slot::new(-1);
    let pointer = if capacity == 0 {
        std::ptr::null_mut()
    } else {
        cells.as_mut_ptr()
    };
    // SAFETY: `cells` holds `capacity` pairs, or the pointer is null with a
    // zero capacity.
    let status = unsafe { acacia_tilemap2d_neighbors(entity, x, y, pointer, capacity as i32, count.out()) };
    assert_eq!(status, StatusCode::Ok);
    let listed = cells.chunks(2).map(|pair| IVec2::new(pair[0], pair[1])).collect();
    (count.get(), listed)
}

#[test]
fn layout_getters_report_every_projection_and_the_stagger() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(2, 2), vec![TileCell2D::EMPTY; 4]);
        assert_eq!(read_u8(|out| acacia_tilemap2d_get_stagger_axis(entity, out)), 0);
        assert_eq!(read_u8(|out| acacia_tilemap2d_get_stagger_index(entity, out)), 0);

        for (projection, code) in [(TilemapProjection::Staggered, 2), (TilemapProjection::Hexagonal, 3)] {
            edit(entity, |tilemap| tilemap.set_projection(projection));
            assert_eq!(read_u8(|out| acacia_tilemap2d_get_projection(entity, out)), code);
        }
        edit(entity, |tilemap| {
            tilemap.set_stagger_axis(TilemapStaggerAxis::X);
            tilemap.set_stagger_index(TilemapStaggerIndex::Even);
            tilemap.set_hex_side_length(6);
        });
        assert_eq!(read_u8(|out| acacia_tilemap2d_get_stagger_axis(entity, out)), 1);
        assert_eq!(read_u8(|out| acacia_tilemap2d_get_stagger_index(entity, out)), 1);
        let mut side = Slot::new(u32::MAX);
        assert_eq!(acacia_tilemap2d_get_hex_side_length(entity, side.out()), StatusCode::Ok);
        assert_eq!(side.get(), 6);
    })
    .expect("no world is bound");
}

#[test]
fn staggered_and_hexagonal_cells_round_trip_through_world_space() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(64, 32), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(4, 4), vec![TileCell2D::EMPTY; 16]);
        with_world_mut(|w| {
            let transform = acacia_ecs::engine::world_transform_2d(Vec2::new(3.0, -1.5), 0.0, Vec2::ONE);
            w.add_component(acacia_core::Entity::from(entity), transform);
        });
        for projection in [TilemapProjection::Staggered, TilemapProjection::Hexagonal] {
            for axis in [TilemapStaggerAxis::X, TilemapStaggerAxis::Y] {
                edit(entity, |tilemap| {
                    tilemap.set_projection(projection);
                    tilemap.set_stagger_axis(axis);
                    tilemap.set_hex_side_length(12);
                });
                for (cx, cy) in [(0, 0), (3, 1), (-2, 4), (1, -3)] {
                    let mut centre = Slot::new(FfiVec2 { x: 0.0, y: 0.0 });
                    assert_eq!(
                        acacia_tilemap2d_tile_to_world(entity, cx, cy, centre.out()),
                        StatusCode::Ok
                    );
                    let [mut out_x, mut out_y] = [Slot::new(i32::MIN), Slot::new(i32::MIN)];
                    assert_eq!(
                        acacia_tilemap2d_world_to_tile(entity, centre.get(), out_x.out(), out_y.out()),
                        StatusCode::Ok
                    );
                    assert_eq!((out_x.get(), out_y.get()), (cx, cy), "{projection:?} {axis:?}");
                }
            }
        }
        // Cell (0, 0)'s centre sits on the tilemap origin; on stagger axis Y
        // with 12 px sides, row 1 is (32 + 12) / 2 px lower and half a tile
        // right, at the default 100 ppu.
        edit(entity, |tilemap| tilemap.set_stagger_axis(TilemapStaggerAxis::Y));
        let mut centre = Slot::new(FfiVec2 { x: 0.0, y: 0.0 });
        assert_eq!(
            acacia_tilemap2d_tile_to_world(entity, 0, 1, centre.out()),
            StatusCode::Ok
        );
        let centre = Vec2::new(centre.get().x, centre.get().y);
        assert!(centre.abs_diff_eq(Vec2::new(3.32, -1.72), 1e-6), "{centre}");
    })
    .expect("no world is bound");
}

#[test]
fn neighbors_list_the_cells_around_a_cell_when_they_fit() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(2, 2), vec![TileCell2D::EMPTY; 4]);
        let (count, cells) = neighbors(entity, 5, -2, 8);
        assert_eq!(count, 8);
        assert_eq!(
            cells[..4],
            [
                IVec2::new(6, -2),
                IVec2::new(5, -1),
                IVec2::new(4, -2),
                IVec2::new(5, -3)
            ]
        );

        edit(entity, |tilemap| tilemap.set_projection(TilemapProjection::Hexagonal));
        let (count, cells) = neighbors(entity, 0, 0, 8);
        assert_eq!(count, 6);
        assert_eq!(cells[0], IVec2::new(1, 0));
        assert!(cells[6..].iter().all(|&cell| cell == IVec2::splat(i32::MIN)));

        let (count, cells) = neighbors(entity, 0, 0, 5);
        assert_eq!(count, 6, "the count arrives even when the cells do not fit");
        assert!(cells.iter().all(|&cell| cell == IVec2::splat(i32::MIN)));
        assert_eq!(neighbors(entity, 0, 0, 0).0, 6);

        let mut count = Slot::new(-1);
        // SAFETY: a null buffer with a non-zero capacity is the refused case.
        let status = unsafe { acacia_tilemap2d_neighbors(entity, 0, 0, std::ptr::null_mut(), 4, count.out()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

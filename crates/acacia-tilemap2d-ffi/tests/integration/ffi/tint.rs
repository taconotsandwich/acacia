//! Tinting a `Tilemap2D` over FFI: a cell's tint palette index, the palette
//! and the layer color, written now or deferred during script dispatch.

use acacia_core::Color;
use acacia_tilemap2d_ffi::{
    acacia_tilemap2d_get_color, acacia_tilemap2d_get_tint_palette, acacia_tilemap2d_set_color,
    acacia_tilemap2d_set_tint, acacia_tilemap2d_set_tint_palette,
};

use super::*;

fn color_of(entity: FfiEntity) -> Color {
    let mut color = Slot::new(Color::CLEAR);
    assert_eq!(acacia_tilemap2d_get_color(entity, color.out()), StatusCode::Ok);
    color.get()
}

fn set_color(entity: FfiEntity, color: Color) -> StatusCode {
    acacia_tilemap2d_set_color(entity, Some(&color))
}

/// A color as C# memory may hold it, which no constructor made.
fn raw_color(channels: [f32; 4]) -> Color {
    // SAFETY: `Color` is four `f32` in order, and every bit pattern is one.
    unsafe { core::mem::transmute(channels) }
}

/// The palette read into a buffer of `capacity` colors: the status, the
/// length the export reported and the colors it copied.
fn read_palette(entity: FfiEntity, capacity: usize) -> (StatusCode, i32, Vec<Color>) {
    let mut colors = vec![Color::CLEAR; capacity];
    let mut len = Slot::new(-1);
    // SAFETY: `colors` holds `capacity` writable colors.
    let status = unsafe { acacia_tilemap2d_get_tint_palette(entity, colors.as_mut_ptr(), capacity as i32, len.out()) };
    (status, len.get(), colors)
}

fn palette_of(entity: FfiEntity) -> Vec<Color> {
    let (status, len, mut colors) = read_palette(entity, 256);
    assert_eq!(status, StatusCode::Ok);
    colors.truncate(len as usize);
    colors
}

fn set_palette(entity: FfiEntity, palette: &[Color]) -> StatusCode {
    // SAFETY: `palette` holds `palette.len()` readable colors.
    unsafe { acacia_tilemap2d_set_tint_palette(entity, palette.as_ptr(), palette.len() as i32) }
}

fn live_tilemap<T>(entity: FfiEntity, read: impl FnOnce(&Tilemap2D) -> T) -> T {
    acacia_scripting_core::ffi::access::read_world(|w| {
        read(
            &w.get_component::<Tilemap2D>(acacia_core::Entity::from(entity))
                .expect("tilemap present"),
        )
    })
    .expect("a world is bound")
}

#[test]
fn set_tile_writes_a_tint_and_get_tile_reads_it() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def(), open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(2, 1), vec![TileCell2D::EMPTY; 2]);

        assert_eq!(acacia_tilemap2d_set_tile(entity, 0, 0, 1, 5, 200), StatusCode::Ok);
        assert_eq!(tinted_cell_at(entity, 0, 0), (1, 5, 200));
        assert_eq!(
            live_tilemap(entity, |t| t.get_tile(Vector2Int::ZERO)),
            TileCell2D::transformed(1, true, false, true).with_tint(200)
        );

        assert_eq!(
            acacia_tilemap2d_set_tile(entity, 1, 0, -1, 0, 4),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "an empty cell has no tint");
        assert_eq!(tinted_cell_at(entity, 1, 0), (-1, 0, 0));
    })
    .expect("no world is bound");
}

#[test]
fn set_tint_tints_only_occupied_cells() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(
            tileset,
            UVec2::new(2, 1),
            vec![TileCell2D::transformed(0, false, true, false), TileCell2D::EMPTY],
        );

        assert_eq!(acacia_tilemap2d_set_tint(entity, 0, 0, 7), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_set_tint(entity, 1, 0, 7), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_set_tint(entity, -4, 9, 7), StatusCode::Ok);

        assert_eq!(tinted_cell_at(entity, 0, 0), (0, 2, 7));
        assert_eq!(tinted_cell_at(entity, 1, 0), (-1, 0, 0));
        assert_eq!(cell_bounds(entity), (0, 0, 2, 1));

        assert_eq!(acacia_tilemap2d_set_tint(entity, 0, 0, 0), StatusCode::Ok);
        assert_eq!(tinted_cell_at(entity, 0, 0), (0, 2, 0));
    })
    .expect("no world is bound");
}

#[test]
fn color_is_white_until_set_and_refuses_channels_out_of_range() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![TileCell2D::EMPTY]);
        assert_eq!(color_of(entity), Color::WHITE);

        let half = Color::new(1.0, 0.5, 0.25, 0.5);
        assert_eq!(set_color(entity, half), StatusCode::Ok);
        assert_eq!(color_of(entity), half);
        assert_eq!(live_tilemap(entity, Tilemap2D::color), half);

        let bright = raw_color([0.0, 1.5, 0.0, 1.0]);
        assert_eq!(set_color(entity, bright), StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            acacia_tilemap::TilemapTintError::ColorOutOfRange(bright).to_string()
        );
        assert_eq!(
            set_color(entity, raw_color([f32::NAN, 0.0, 0.0, 1.0])),
            StatusCode::InvalidArgument
        );
        assert_eq!(color_of(entity), half);

        assert_eq!(acacia_tilemap2d_set_color(entity, None), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "color: null pointer");
        assert_eq!(
            acacia_tilemap2d_get_color(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_color: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn tint_palette_reads_its_length_and_copies_only_when_it_fits() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![TileCell2D::EMPTY]);
        assert!(palette_of(entity).is_empty());

        let palette = [Color::WHITE, Color::RED, Color::new(0.0, 0.5, 1.0, 0.5)];
        assert_eq!(set_palette(entity, &palette), StatusCode::Ok);
        assert_eq!(palette_of(entity), palette);
        assert_eq!(live_tilemap(entity, |t| t.tint_palette().to_vec()), palette);

        // A length query and a short buffer receive the length and no colors.
        let mut len = Slot::new(-1);
        // SAFETY: a null buffer is a length query and is never written.
        let status = unsafe { acacia_tilemap2d_get_tint_palette(entity, std::ptr::null_mut(), 0, len.out()) };
        assert_eq!((status, len.get()), (StatusCode::Ok, 3));
        assert_eq!(read_palette(entity, 2), (StatusCode::Ok, 3, vec![Color::CLEAR; 2]));

        // SAFETY: a null length output is refused before the buffer is written.
        let status = unsafe { acacia_tilemap2d_get_tint_palette(entity, std::ptr::null_mut(), 0, Out::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_len: null pointer");
        let mut buf = [Color::CLEAR; 1];
        // SAFETY: a negative capacity is refused before `buf` is written.
        let status = unsafe { acacia_tilemap2d_get_tint_palette(entity, buf.as_mut_ptr(), -1, len.out()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_colors: negative length -1");

        assert_eq!(set_palette(entity, &[]), StatusCode::Ok);
        assert!(palette_of(entity).is_empty());
    })
    .expect("no world is bound");
}

#[test]
fn set_tint_palette_refuses_what_the_tilemap_refuses() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(1, 1), vec![TileCell2D::EMPTY]);
        let palette = [Color::WHITE, Color::BLUE];
        assert_eq!(set_palette(entity, &palette), StatusCode::Ok);

        let full = vec![Color::WHITE; 256];
        assert_eq!(set_palette(entity, &full), StatusCode::Ok);
        assert_eq!(palette_of(entity), full);
        assert_eq!(set_palette(entity, &palette), StatusCode::Ok);

        // SAFETY: a length past 256 is refused before `colors` is read.
        let status = unsafe { acacia_tilemap2d_set_tint_palette(entity, std::ptr::null(), 257) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            acacia_tilemap::TilemapTintError::TooManyColors(257).to_string()
        );
        assert_eq!(set_palette(entity, &[Color::BLACK]), StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            acacia_tilemap::TilemapTintError::FirstColorNotWhite(Color::BLACK).to_string()
        );
        assert_eq!(
            set_palette(entity, &[Color::WHITE, raw_color([0.0, 0.0, 0.0, 2.0])]),
            StatusCode::InvalidArgument
        );
        // SAFETY: a null pointer with a nonzero length is refused before it is
        // read.
        let status = unsafe { acacia_tilemap2d_set_tint_palette(entity, std::ptr::null(), 2) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "colors: null pointer with length 2");
        // SAFETY: a negative length is refused before `colors` is read.
        let status = unsafe { acacia_tilemap2d_set_tint_palette(entity, palette.as_ptr(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "colors: negative length -1");
        assert_eq!(palette_of(entity), palette);
    })
    .expect("no world is bound");
}

#[test]
fn tint_calls_without_a_tilemap_report_component_not_found() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_tilemap2d_set_tint(entity, 0, 0, 1),
            StatusCode::ComponentNotFound
        );
        assert_eq!(peek_last_error(), "entity has no Tilemap2D");
        let mut color = Slot::new(Color::CLEAR);
        assert_eq!(
            acacia_tilemap2d_get_color(entity, color.out()),
            StatusCode::ComponentNotFound
        );
        assert_eq!(set_color(entity, Color::WHITE), StatusCode::ComponentNotFound);
        assert_eq!(read_palette(entity, 4).0, StatusCode::ComponentNotFound);
        assert_eq!(set_palette(entity, &[]), StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn deferred_tint_writes_read_back_and_land_at_the_flush() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let tileset = loaded_tileset_handle(UVec2::new(16, 16), vec![open_def()]);
        let entity = spawn_tilemap(tileset, UVec2::new(2, 1), vec![TileCell2D::new(0), TileCell2D::EMPTY]);
        let e = acacia_core::Entity::from(entity);
        let palette = [Color::WHITE, Color::GREEN];
        let layer = Color::new(0.5, 0.5, 0.5, 1.0);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(acacia_tilemap2d_set_tint(entity, 0, 0, 1), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_set_tile(entity, 1, 0, 0, 1, 0), StatusCode::Ok);
        assert_eq!(acacia_tilemap2d_set_tint(entity, 1, 0, 9), StatusCode::Ok);
        assert_eq!(set_color(entity, layer), StatusCode::Ok);
        assert_eq!(set_palette(entity, &palette), StatusCode::Ok);
        // Refusals still come at call time.
        assert_eq!(
            set_color(entity, raw_color([2.0, 0.0, 0.0, 1.0])),
            StatusCode::InvalidArgument
        );
        assert_eq!(set_palette(entity, &[Color::RED]), StatusCode::InvalidArgument);

        // The calling script reads its own pending writes...
        assert_eq!(tinted_cell_at(entity, 0, 0), (0, 0, 1));
        assert_eq!(tinted_cell_at(entity, 1, 0), (0, 1, 9));
        assert_eq!(color_of(entity), layer);
        assert_eq!(palette_of(entity), palette);

        // ...while the live component is untouched until the flush.
        scope.with_mut(|world| {
            let live = world.get_component::<Tilemap2D>(e).expect("tilemap present");
            assert_eq!(live.get_tile(Vector2Int::ZERO), TileCell2D::new(0));
            assert_eq!(live.color(), Color::WHITE);
            assert!(live.tint_palette().is_empty());
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            let live = world.get_component::<Tilemap2D>(e).expect("tilemap present");
            assert_eq!(live.get_tile(Vector2Int::ZERO), TileCell2D::new(0).with_tint(1));
            assert_eq!(
                live.get_tile(Vector2Int::new(1, 0)),
                TileCell2D::transformed(0, true, false, false).with_tint(9)
            );
            assert_eq!(live.color(), layer);
            assert_eq!(live.tint_palette(), palette);
        });
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

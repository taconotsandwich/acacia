use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, RectInt};
use acacia_loader::Handle;

use super::*;
use crate::{TileCell2D, TileData2D, Tileset2D};

fn tilemap(tiles: Vec<TileCell2D>) -> Tilemap2D {
    let width = tiles.len() as i32;
    Tilemap2D::with_tiles(
        Handle::<Tileset2D>::new(AssetId::new()),
        Handle::<TileData2D>::new(AssetId::new()),
        RectInt::new(IVec2::ZERO, IVec2::new(width, 1)),
        SortLayer::new(0),
        SortOrder::new(0),
        tiles,
    )
    .expect("one cell per bounds cell")
}

fn grey(level: f32) -> Color {
    Color::new(level, level, level, 1.0)
}

#[test]
fn a_new_tilemap_is_untinted() {
    let map = tilemap(vec![TileCell2D::new(1)]);
    assert_eq!(map.color(), Color::WHITE);
    assert!(map.tint_palette().is_empty());
    assert_eq!(map.get_tint(IVec2::ZERO), 0);
}

#[test]
fn set_tint_writes_only_occupied_cells() {
    let mut map = tilemap(vec![TileCell2D::transformed(4, true, false, true), TileCell2D::EMPTY]);

    map.set_tint(IVec2::new(0, 0), 200);
    map.set_tint(IVec2::new(1, 0), 9);
    map.set_tint(IVec2::new(5, 0), 9);

    assert_eq!(map.get_tint(IVec2::new(0, 0)), 200);
    assert_eq!(
        map.get_tile(IVec2::new(0, 0)),
        TileCell2D::transformed(4, true, false, true).with_tint(200)
    );
    assert_eq!(map.get_tile(IVec2::new(1, 0)), TileCell2D::EMPTY);
    assert_eq!(map.get_tint(IVec2::new(1, 0)), 0);
    assert_eq!(map.get_tint(IVec2::new(5, 0)), 0);
    assert_eq!(map.cell_bounds(), RectInt::new(IVec2::ZERO, IVec2::new(2, 1)));
}

#[test]
fn set_tint_moves_the_revision_only_on_a_change() {
    let mut map = tilemap(vec![TileCell2D::new(1), TileCell2D::EMPTY]);

    let before = map.content_revision();
    map.set_tint(IVec2::new(0, 0), 3);
    let tinted = map.content_revision();
    assert_ne!(tinted, before);

    map.set_tint(IVec2::new(0, 0), 3);
    map.set_tint(IVec2::new(1, 0), 3);
    assert_eq!(map.content_revision(), tinted);
}

#[cfg(feature = "render")]
#[test]
fn set_tint_redraws_only_its_row() {
    use crate::tilemap::dirty_marks::DirtyInvalidation;

    let mut map = Tilemap2D::with_tiles(
        Handle::<Tileset2D>::new(AssetId::new()),
        Handle::<TileData2D>::new(AssetId::new()),
        RectInt::new(IVec2::new(-3, 7), IVec2::new(1, 3)),
        SortLayer::new(0),
        SortOrder::new(0),
        vec![TileCell2D::new(0); 3],
    )
    .expect("one cell per bounds cell");
    let observed = map.content_revision();

    map.set_tint(IVec2::new(-3, 9), 1);

    assert_eq!(map.render_rows_since(observed), DirtyInvalidation::Keys(vec![2]));
}

#[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
#[test]
fn set_tint_leaves_the_colliders_clean() {
    use crate::tilemap::dirty_marks::DirtyInvalidation;

    let mut map = tilemap(vec![TileCell2D::new(0)]);
    let observed = map.content_revision();

    map.set_tint(IVec2::ZERO, 1);

    assert_eq!(map.collision_invalidation_since(observed), DirtyInvalidation::None);
}

#[test]
fn the_palette_holds_up_to_256_colors_starting_with_white() {
    let mut map = tilemap(vec![TileCell2D::new(0)]);

    let full: Vec<Color> = (0..256).map(|i| grey(1.0 - i as f32 / 255.0)).collect();
    assert_eq!(map.set_tint_palette(&full), Ok(()));
    assert_eq!(map.tint_palette(), full.as_slice());

    let mut too_long = full.clone();
    too_long.push(Color::BLACK);
    assert_eq!(
        map.set_tint_palette(&too_long),
        Err(TilemapTintError::TooManyColors(257))
    );
    assert_eq!(
        map.set_tint_palette(&[grey(0.5), Color::WHITE]),
        Err(TilemapTintError::FirstColorNotWhite(grey(0.5)))
    );
    assert_eq!(map.tint_palette(), full.as_slice());

    assert_eq!(map.set_tint_palette(&[]), Ok(()));
    assert!(map.tint_palette().is_empty());
}

#[test]
fn palette_colors_need_channels_in_range() {
    let mut map = tilemap(vec![TileCell2D::new(0)]);
    let palette = [Color::WHITE, grey(0.25)];
    map.set_tint_palette(&palette).unwrap();

    for bad in [
        Color::new(1.5, 0.0, 0.0, 1.0),
        Color::new(0.0, -0.1, 0.0, 1.0),
        Color::new(0.0, 0.0, f32::NAN, 1.0),
        Color::new(0.0, 0.0, 0.0, f32::INFINITY),
    ] {
        let err = map.set_tint_palette(&[Color::WHITE, bad]).unwrap_err();
        assert!(matches!(err, TilemapTintError::ColorOutOfRange(_)), "{bad:?}: {err:?}");
    }
    assert_eq!(map.tint_palette(), palette.as_slice());
}

#[test]
fn set_tint_palette_moves_the_revision_only_on_a_change() {
    let mut map = tilemap(vec![TileCell2D::new(0)]);
    let before = map.content_revision();

    map.set_tint_palette(&[]).unwrap();
    assert_eq!(map.content_revision(), before);

    map.set_tint_palette(&[Color::WHITE, grey(0.5)]).unwrap();
    let changed = map.content_revision();
    assert_ne!(changed, before);

    map.set_tint_palette(&[Color::WHITE, grey(0.5)]).unwrap();
    assert_eq!(map.content_revision(), changed);
    assert!(map.set_tint_palette(&[grey(0.0)]).is_err());
    assert_eq!(map.content_revision(), changed);
}

#[test]
fn set_color_checks_and_keeps_the_layer_color() {
    let mut map = tilemap(vec![TileCell2D::new(0)]);
    let before = map.content_revision();

    let half = Color::new(1.0, 0.5, 0.0, 0.5);
    assert_eq!(map.set_color(half), Ok(()));
    assert_eq!(map.color(), half);
    let changed = map.content_revision();
    assert_ne!(changed, before);

    map.set_color(half).unwrap();
    assert_eq!(map.content_revision(), changed);

    let bright = Color::new(2.0, 0.0, 0.0, 1.0);
    assert_eq!(map.set_color(bright), Err(TilemapTintError::ColorOutOfRange(bright)));
    let invisible = Color::new(0.0, 0.0, 0.0, -1.0);
    assert_eq!(
        map.set_color(invisible),
        Err(TilemapTintError::ColorOutOfRange(invisible))
    );
    assert_eq!(map.color(), half);
    assert_eq!(map.content_revision(), changed);

    assert_eq!(map.set_color(Color::new(0.0, 0.0, 0.0, 0.0)), Ok(()));
    assert_eq!(map.set_color(Color::WHITE), Ok(()));
}

#[test]
fn engine_hooks_check_then_apply_the_tint() {
    use crate::engine::tilemap2d::{
        apply_tilemap_2d_color, apply_tilemap_2d_tint_palette, check_tilemap_2d_color, check_tilemap_2d_tint_palette,
    };

    let mut map = tilemap(vec![TileCell2D::new(0)]);
    let color = Color::new(0.5, 0.5, 1.0, 1.0);
    let checked = check_tilemap_2d_color(&map, color).unwrap();
    assert_eq!(checked, color);
    apply_tilemap_2d_color(&mut map, checked);
    assert_eq!(map.color(), color);
    let bad = Color::new(-1.0, 0.0, 0.0, 1.0);
    assert_eq!(
        check_tilemap_2d_color(&map, bad),
        Err(TilemapTintError::ColorOutOfRange(bad))
    );

    let palette = [Color::WHITE, grey(0.5)];
    let checked = check_tilemap_2d_tint_palette(&map, &palette).unwrap();
    assert_eq!(checked, palette);
    apply_tilemap_2d_tint_palette(&mut map, checked);
    assert_eq!(map.tint_palette(), palette);
    assert_eq!(
        check_tilemap_2d_tint_palette(&map, &[grey(0.5)]),
        Err(TilemapTintError::FirstColorNotWhite(grey(0.5)))
    );
    assert_eq!(map.tint_palette(), palette);
}

#[test]
fn errors_name_what_was_refused() {
    assert_eq!(
        TilemapTintError::TooManyColors(300).to_string(),
        "a tint palette holds at most 256 colors, not 300"
    );
    assert!(
        TilemapTintError::FirstColorNotWhite(Color::BLACK)
            .to_string()
            .starts_with("a tint palette starts with white, not ")
    );
    assert!(
        TilemapTintError::ColorOutOfRange(Color::BLACK)
            .to_string()
            .ends_with(" needs every channel finite and in 0..=1")
    );
}

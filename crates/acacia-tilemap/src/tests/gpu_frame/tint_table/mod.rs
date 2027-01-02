use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::{AssetId, RectInt, Vector2Int};
use acacia_loader::Handle;

use super::*;
use crate::tile_data::{TileCell2D, TileData2D};
use crate::tileset::Tileset2D;

fn tilemap() -> Tilemap2D {
    Tilemap2D::default()
        .with_tileset_handle(Handle::<Tileset2D>::new(AssetId::new()))
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
        .with_cells(
            TileData2D::new(
                RectInt::new(Vector2Int::ZERO, Vector2Int::ONE),
                vec![TileCell2D::new(0)],
            )
            .unwrap(),
        )
}

fn linear(color: Color) -> [f32; 4] {
    color.to_linear().to_array()
}

#[test]
fn an_untinted_tilemap_draws_every_index_white() {
    let mut table = TilemapTintTable::new();
    assert!(table.sync(&tilemap()), "the first sync builds the table");
    assert_eq!(table.entries().len(), 256);
    assert!(table.entries().iter().all(|entry| *entry == [1.0; 4]));
}

#[test]
fn entries_multiply_the_palette_by_the_layer_color_in_linear_light() {
    let mut map = tilemap();
    let palette = [
        Color::WHITE,
        Color::new(0.5, 0.25, 1.0, 1.0),
        Color::new(1.0, 0.0, 0.0, 0.5),
    ];
    let layer = Color::new(0.5, 1.0, 0.75, 0.8);
    map.set_tint_palette(&palette).unwrap();
    map.set_color(layer);

    let mut table = TilemapTintTable::new();
    assert!(table.sync(&map));
    let layer = layer.to_linear();
    for (index, color) in palette.iter().enumerate() {
        assert_eq!(
            table.entries()[index],
            (color.to_linear() * layer).to_array(),
            "{index}"
        );
    }
    // Past the palette's end every index draws the layer color alone.
    for index in palette.len()..256 {
        assert_eq!(table.entries()[index], layer.to_array(), "{index}");
    }
    assert_eq!(table.entries()[1][3], 0.8);
    assert_eq!(table.entries()[2][3], 0.4);
}

#[test]
fn sync_rebuilds_only_when_the_color_or_palette_changes() {
    let mut map = tilemap();
    let mut table = TilemapTintTable::new();
    assert!(table.sync(&map));
    assert!(!table.sync(&map));

    map.set_tint(Vector2Int::ZERO, 9);
    assert!(!table.sync(&map), "a cell's tint index leaves the table alone");

    map.set_tint_palette(&[Color::WHITE, Color::BLUE]).unwrap();
    assert!(table.sync(&map));
    assert_eq!(table.entries()[1], linear(Color::BLUE));
    assert!(!table.sync(&map));

    map.set_color(Color::GREEN);
    assert!(table.sync(&map));
    assert_eq!(table.entries()[1], [0.0, 0.0, 0.0, 1.0], "blue times green");
    assert_eq!(table.entries()[0], linear(Color::GREEN));

    map.set_tint_palette(&[Color::WHITE]).unwrap();
    assert!(table.sync(&map));
    assert_eq!(
        table.entries()[1],
        linear(Color::GREEN),
        "a shorter palette draws the rest white"
    );

    map.set_tint_palette(&[]).unwrap();
    map.set_color(Color::WHITE);
    assert!(table.sync(&map));
    assert!(table.entries().iter().all(|entry| *entry == [1.0; 4]));
}

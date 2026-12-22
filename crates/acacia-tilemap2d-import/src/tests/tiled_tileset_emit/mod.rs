use std::collections::BTreeMap;

use crate::tiled_tileset::{TiledTileset, TilesetImage};

use super::{TiledTilesetAssetScope, slice_tileset_into_emissions};

#[test]
fn slice_tileset_into_emissions_places_second_row_using_margin_plus_pitch() {
    let tileset = TiledTileset {
        name: "Grid".to_string(),
        tile_width: 16,
        tile_height: 16,
        tile_count: 4,
        columns: 2,
        spacing: 2,
        margin: 4,
        image: TilesetImage {
            source: "grid.png".to_string(),
            width: 44,
            height: 44,
        },
        tiles: Vec::new(),
        properties: BTreeMap::new(),
    };

    let emissions = slice_tileset_into_emissions(&tileset, &TiledTilesetAssetScope::standalone());
    assert_eq!(emissions.len(), 4);
    assert_eq!(emissions[2].rect.min().y, 22.0);
    assert_eq!(emissions[2].rect.max().y, 38.0);
}

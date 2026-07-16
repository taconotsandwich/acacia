use super::*;

use super::support::{make_ctx, make_temp_dir, write_solid_png, TMJ_TWO_TILE_LAYERS};

// -----------------------------------------------------------------------
// Test 3: Tile layer data round-trips through TileDataLoader
// -----------------------------------------------------------------------

#[test]
fn tile_layer_data_round_trips_through_tile_data_loader() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);
    let map_path = dir.join("level.tmj");
    fs::write(&map_path, TMJ_TWO_TILE_LAYERS).expect("write tmj");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter.import(&mut ctx).expect("import");

    // Find the TileData output for the first tile layer (ground).
    let tiledata_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TileData" && o.subasset.as_deref() == Some("tiledata/1"))
        .expect("tiledata/1 output");

    let bytes = fs::read(&tiledata_output.output_path).expect("read bin");
    let mut lctx = LoadContext::new(AssetId::new());
    let tile_data = TileDataLoader.load(&bytes, &mut lctx).expect("load");

    // ground layer: [1,1,1,1,1,0,0,1,1,0,0,1,1,1,1,1]
    // GID 1 -> local 0 (first_gid=1, so local = gid - 1 = 0)
    // GID 0 -> None
    let expected: Vec<Option<u16>> = vec![
        Some(0),
        Some(0),
        Some(0),
        Some(0),
        Some(0),
        None,
        None,
        Some(0),
        Some(0),
        None,
        None,
        Some(0),
        Some(0),
        Some(0),
        Some(0),
        Some(0),
    ];
    assert_eq!(
        tile_data.tiles, expected,
        "decoded TileData should match expected tiles"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test 3b: Tile layer rows are reversed on import (Tiled is +Y down,
// the engine renders Y-up). Uses vertically asymmetric data so the
// reversal is actually observable.
// -----------------------------------------------------------------------

#[test]
fn tile_layer_rows_are_reversed_for_y_up_rendering() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);

    // 2x3 layer, row-major top-down:
    //   row 0 (top):    [gid 1, gid 0]
    //   row 1 (middle): [gid 0, gid 2]
    //   row 2 (bottom): [gid 3, gid 3]
    // firstgid = 1 so gid g -> local (g - 1); gid 0 -> None.
    let map_json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 2,
            "height": 3,
            "tilewidth": 16,
            "tileheight": 16,
            "infinite": false,
            "tilesets": [{
                "firstgid": 1,
                "name": "Terrain",
                "tilewidth": 16,
                "tileheight": 16,
                "tilecount": 4,
                "columns": 2,
                "image": "terrain.png",
                "imagewidth": 32,
                "imageheight": 32,
                "tiles": []
            }],
            "layers": [{
                "type": "tilelayer",
                "id": 1,
                "name": "ground",
                "width": 2,
                "height": 3,
                "data": [1, 0, 0, 2, 3, 3]
            }]
        }"#;

    let map_path = dir.join("level.tmj");
    fs::write(&map_path, map_json).expect("write tmj");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter.import(&mut ctx).expect("import");

    let tiledata_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TileData")
        .expect("TileData output");

    let bytes = fs::read(&tiledata_output.output_path).expect("read bin");
    let mut lctx = LoadContext::new(AssetId::new());
    let tile_data = TileDataLoader.load(&bytes, &mut lctx).expect("load");

    // Rows reversed bottom-to-top so Tiled's top row renders at the top
    // of the Y-up world:
    //   stored row 0 = Tiled bottom [gid 3, gid 3] -> [Some(2), Some(2)]
    //   stored row 1 = Tiled middle [gid 0, gid 2] -> [None, Some(1)]
    //   stored row 2 = Tiled top    [gid 1, gid 0] -> [Some(0), None]
    assert_eq!(
        tile_data.tiles,
        vec![Some(2), Some(2), None, Some(1), Some(0), None],
        "import must reverse layer rows for Y-up rendering"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test 5: Flip bits in GID are masked off
// -----------------------------------------------------------------------

#[test]
fn flip_bits_in_gid_are_masked_off() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);

    // GID 1 with horizontal flip bit set = 0x80000001.
    // After masking: actual gid = 1, local id = 0.
    let map_json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 2,
            "height": 1,
            "tilewidth": 16,
            "tileheight": 16,
            "infinite": false,
            "tilesets": [{
                "firstgid": 1,
                "name": "Terrain",
                "tilewidth": 16,
                "tileheight": 16,
                "tilecount": 4,
                "columns": 2,
                "image": "terrain.png",
                "imagewidth": 32,
                "imageheight": 32,
                "tiles": []
            }],
            "layers": [{
                "type": "tilelayer",
                "id": 1,
                "name": "ground",
                "width": 2,
                "height": 1,
                "data": [2147483649, 1]
            }]
        }"#;
    // 2147483649 = 0x80000001

    let map_path = dir.join("level.tmj");
    fs::write(&map_path, map_json).expect("write tmj");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter.import(&mut ctx).expect("import");

    let tiledata_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TileData")
        .expect("TileData output");

    let bytes = fs::read(&tiledata_output.output_path).expect("read bin");
    let mut lctx = LoadContext::new(AssetId::new());
    let tile_data = TileDataLoader.load(&bytes, &mut lctx).expect("load");

    // Both GIDs map to local id 0 (gid 1 -> local 0, flipped gid 1 -> local 0).
    assert_eq!(
        tile_data.tiles,
        vec![Some(0), Some(0)],
        "flip bits should be masked off, both tiles should be local id 0"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test 6: Unknown GID outside first tileset range warns and skips
// -----------------------------------------------------------------------

#[test]
fn unknown_gid_outside_first_tileset_range_warns_and_skips() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);

    // Tileset has tilecount=4, firstgid=1, so valid range is [1, 4].
    // GID 99 is out of range.
    let map_json = r#"{
            "tiledversion": "1.10.0",
            "orientation": "orthogonal",
            "renderorder": "right-down",
            "width": 2,
            "height": 1,
            "tilewidth": 16,
            "tileheight": 16,
            "infinite": false,
            "tilesets": [{
                "firstgid": 1,
                "name": "Terrain",
                "tilewidth": 16,
                "tileheight": 16,
                "tilecount": 4,
                "columns": 2,
                "image": "terrain.png",
                "imagewidth": 32,
                "imageheight": 32,
                "tiles": []
            }],
            "layers": [{
                "type": "tilelayer",
                "id": 1,
                "name": "ground",
                "width": 2,
                "height": 1,
                "data": [1, 99]
            }]
        }"#;

    let map_path = dir.join("level.tmj");
    fs::write(&map_path, map_json).expect("write tmj");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter.import(&mut ctx).expect("import");

    let tiledata_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TileData")
        .expect("TileData output");

    let bytes = fs::read(&tiledata_output.output_path).expect("read bin");
    let mut lctx = LoadContext::new(AssetId::new());
    let tile_data = TileDataLoader.load(&bytes, &mut lctx).expect("load");

    // GID 1 -> local 0; GID 99 -> None (out of range).
    assert_eq!(
        tile_data.tiles,
        vec![Some(0), None],
        "out-of-range GID should decode to None"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// -----------------------------------------------------------------------
// Test 11: TMX layers without id= produce distinct tiledata subassets
// -----------------------------------------------------------------------

#[test]
fn tmx_layers_without_id_emit_distinct_tiledata_subassets() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);

    let map_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="0.9.0" orientation="orthogonal" renderorder="right-down"
     width="2" height="2" tilewidth="16" tileheight="16" infinite="0">
    <tileset firstgid="1" name="Terrain" tilewidth="16" tileheight="16" tilecount="4" columns="2">
        <image source="terrain.png" width="32" height="32"/>
    </tileset>
    <layer name="Alpha" width="2" height="2">
        <data encoding="csv">1,0,0,1</data>
    </layer>
    <layer name="Beta" width="2" height="2">
        <data encoding="csv">0,1,1,0</data>
    </layer>
    <layer name="Gamma" width="2" height="2">
        <data encoding="csv">1,1,0,0</data>
    </layer>
</map>"#;

    let map_path = dir.join("level.tmx");
    fs::write(&map_path, map_xml).expect("write tmx");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter
        .import(&mut ctx)
        .expect("import should succeed");

    let tiledata_outputs: Vec<_> = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "TileData")
        .collect();

    assert_eq!(tiledata_outputs.len(), 3, "expected 3 TileData outputs");

    let subasset_keys: Vec<_> = tiledata_outputs
        .iter()
        .filter_map(|o| o.subasset.as_deref())
        .collect();
    let unique_keys: std::collections::HashSet<_> = subasset_keys.iter().collect();
    assert_eq!(
        unique_keys.len(),
        3,
        "all three TileData subassets must have distinct keys, got: {subasset_keys:?}"
    );

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

// -----------------------------------------------------------------------
// Test 12: Tileset without tilecount derives it from image dimensions
// -----------------------------------------------------------------------

#[test]
fn tileset_without_tilecount_derives_from_image_dimensions() {
    let dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    // 32x32 image, 16x16 tiles: 2 columns, 2 rows = 4 tiles.
    write_solid_png(&dir.join("terrain.png"), 32, 32, [100, 150, 200, 255]);

    let map_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="0.9.0" orientation="orthogonal" renderorder="right-down"
     width="1" height="1" tilewidth="16" tileheight="16" infinite="0">
    <tileset firstgid="1" name="Terrain" tilewidth="16" tileheight="16">
        <image source="terrain.png" width="32" height="32"/>
    </tileset>
    <layer id="1" name="Ground" width="1" height="1">
        <data encoding="csv">1</data>
    </layer>
</map>"#;

    let map_path = dir.join("level.tmx");
    fs::write(&map_path, map_xml).expect("write tmx");

    let mut ctx = make_ctx(&map_path, &cache_dir);
    let result = TiledMapImporter
        .import(&mut ctx)
        .expect("import should succeed");

    let tiledata_output = result
        .outputs
        .iter()
        .find(|o| o.type_name == "TileData")
        .expect("TileData output");

    let bytes = fs::read(&tiledata_output.output_path).expect("read bin");
    let mut lctx = acacia_loader::loader::LoadContext::new(acacia_core::AssetId::new());
    let tile_data = acacia_tilemap::tile_data::TileDataLoader
        .load(&bytes, &mut lctx)
        .expect("load tile data");

    // GID 1 with first_gid=1 -> local id 0 (in range 0..4 tiles).
    assert_eq!(
        tile_data.tiles,
        vec![Some(0)],
        "GID 1 should map to local id 0 when tile_count derived from image"
    );

    let sprite_count = result
        .outputs
        .iter()
        .filter(|o| o.type_name == "Sprite")
        .count();
    assert_eq!(sprite_count, 4, "32x32 / 16x16 = 4 tiles -> 4 sprites");

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

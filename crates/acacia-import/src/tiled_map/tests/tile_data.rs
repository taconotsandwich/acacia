use crate::tiled_map::*;
use base64::Engine as _;

use super::support::*;

#[test]
fn tmj_minimal_csv_tile_layer() {
    let map = from_tmj_str(TMJ_MINIMAL_CSV).unwrap();
    assert_eq!(map.width, 4);
    assert_eq!(map.height, 4);
    assert_eq!(map.tile_width, 16);
    assert_eq!(map.tile_height, 16);
    assert_eq!(map.layers.len(), 1);
    let Layer::Tile(ref layer) = map.layers[0] else {
        panic!("expected tile layer");
    };
    assert_eq!(layer.name, "Ground");
    assert_eq!(layer.data, BORDER_DATA.to_vec());
}

#[test]
fn tmx_minimal_csv_tile_layer() {
    let map = from_tmx_str(TMX_MINIMAL_CSV).unwrap();
    assert_eq!(map.width, 4);
    assert_eq!(map.height, 4);
    assert_eq!(map.tile_width, 16);
    assert_eq!(map.tile_height, 16);
    assert_eq!(map.layers.len(), 1);
    let Layer::Tile(ref layer) = map.layers[0] else {
        panic!("expected tile layer");
    };
    assert_eq!(layer.name, "Ground");
    assert_eq!(layer.data, BORDER_DATA.to_vec());
}

#[test]
fn tmx_base64_uncompressed_tile_layer() {
    let b64 = make_base64_raw();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
 width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
<layer id="1" name="Ground" width="4" height="4">
    <data encoding="base64">{b64}</data>
</layer>
</map>"#
    );
    let map = from_tmx_str(&xml).unwrap();
    let Layer::Tile(ref layer) = map.layers[0] else {
        panic!("expected tile layer");
    };
    assert_eq!(layer.data, BORDER_DATA.to_vec());
}

#[test]
fn tmx_base64_zlib_tile_layer() {
    let b64 = make_base64_zlib();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
 width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
<layer id="1" name="Ground" width="4" height="4">
    <data encoding="base64" compression="zlib">{b64}</data>
</layer>
</map>"#
    );
    let map = from_tmx_str(&xml).unwrap();
    let Layer::Tile(ref layer) = map.layers[0] else {
        panic!("expected tile layer");
    };
    assert_eq!(layer.data, BORDER_DATA.to_vec());
}

#[test]
fn tmx_base64_gzip_tile_layer() {
    let b64 = make_base64_gzip();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
 width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
<layer id="1" name="Ground" width="4" height="4">
    <data encoding="base64" compression="gzip">{b64}</data>
</layer>
</map>"#
    );
    let map = from_tmx_str(&xml).unwrap();
    let Layer::Tile(ref layer) = map.layers[0] else {
        panic!("expected tile layer");
    };
    assert_eq!(layer.data, BORDER_DATA.to_vec());
}

#[test]
fn tmx_base64_zstd_tile_layer() {
    let b64 = make_base64_zstd();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
 width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
<layer id="1" name="Ground" width="4" height="4">
    <data encoding="base64" compression="zstd">{b64}</data>
</layer>
</map>"#
    );
    let map = from_tmx_str(&xml).unwrap();
    let Layer::Tile(ref layer) = map.layers[0] else {
        panic!("expected tile layer");
    };
    assert_eq!(layer.data, BORDER_DATA.to_vec());
}

#[test]
fn tile_data_length_mismatch_returns_error() {
    let json = r#"{
        "tiledversion": "1.10.0",
        "orientation": "orthogonal",
        "renderorder": "right-down",
        "width": 4, "height": 4,
        "tilewidth": 16, "tileheight": 16,
        "infinite": false,
        "tilesets": [],
        "layers": [{
            "type": "tilelayer",
            "id": 1,
            "name": "Bad",
            "width": 4,
            "height": 4,
            "data": [1, 2, 3]
        }]
    }"#;
    let err = from_tmj_str(json).unwrap_err();
    assert!(
        matches!(
            err,
            TiledParseError::TileDataLength {
                expected: 16,
                actual: 3
            }
        ),
        "got: {err:?}"
    );
}

#[test]
fn tmx_missing_data_element_returns_length_error() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
 width="2" height="2" tilewidth="16" tileheight="16" infinite="0">
<layer id="1" name="Empty" width="2" height="2">
</layer>
</map>"#;
    let err = from_tmx_str(xml).unwrap_err();
    assert!(
        matches!(
            err,
            TiledParseError::TileDataLength {
                expected: 4,
                actual: 0
            }
        ),
        "got: {err:?}"
    );
}

#[test]
fn flip_bits_preserved_in_gid() {
    // 0x80000000 = horizontal flip bit, gid=1
    let flipped: u32 = 0x8000_0001;
    let bytes: Vec<u8> = std::iter::once(flipped)
        .flat_map(|g| g.to_le_bytes())
        .collect();
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
 width="1" height="1" tilewidth="16" tileheight="16" infinite="0">
<layer id="1" name="Flip" width="1" height="1">
    <data encoding="base64">{b64}</data>
</layer>
</map>"#
    );
    let map = from_tmx_str(&xml).unwrap();
    let Layer::Tile(ref layer) = map.layers[0] else {
        panic!("expected tile layer");
    };
    assert_eq!(layer.data[0], 0x8000_0001);
}

// ── Fix 1: layer id fallback ─────────────────────────────────────────────

#[test]
fn tmx_layers_without_id_get_unique_fallback_ids() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="0.9.0" orientation="orthogonal" renderorder="right-down"
 width="2" height="2" tilewidth="16" tileheight="16" infinite="0">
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
    let map = from_tmx_str(xml).unwrap();
    assert_eq!(map.layers.len(), 3);
    let ids: Vec<u32> = map
        .layers
        .iter()
        .map(|l| match l {
            Layer::Tile(tl) => tl.id,
            Layer::Object(ol) => ol.id,
        })
        .collect();
    let unique: std::collections::HashSet<u32> = ids.iter().copied().collect();
    assert_eq!(
        unique.len(),
        3,
        "all three layers should have distinct ids, got: {ids:?}"
    );
    assert!(ids.iter().all(|&id| id != 0), "no id should remain 0");
}

// ── Fix 2: <tile gid="N"/> XML children in <data> ───────────────────────

#[test]
fn tmx_tile_element_children_in_data_with_no_encoding() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map tiledversion="0.9.0" orientation="orthogonal" renderorder="right-down"
 width="2" height="2" tilewidth="16" tileheight="16" infinite="0">
<layer id="1" name="Ground" width="2" height="2">
    <data>
        <tile gid="3"/>
        <tile gid="1"/>
        <tile gid="0"/>
        <tile gid="2"/>
    </data>
</layer>
</map>"#;
    let map = from_tmx_str(xml).unwrap();
    assert_eq!(map.layers.len(), 1);
    let Layer::Tile(ref layer) = map.layers[0] else {
        panic!("expected tile layer");
    };
    assert_eq!(
        layer.data,
        vec![3u32, 1, 0, 2],
        "tile element gids should be collected in order"
    );
}

// ── Fix 3: derive tile_count/columns from image dimensions ───────────────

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
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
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
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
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
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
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
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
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
        "version": "1.10", "tiledversion": "1.10.0",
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
            "encoding": "csv", "data": [1, 2, 3]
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
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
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
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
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

#[test]
fn tmx_layer_without_id_is_rejected() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.0" orientation="orthogonal" renderorder="right-down"
 width="2" height="2" tilewidth="16" tileheight="16" infinite="0">
<layer name="Alpha" width="2" height="2">
    <data encoding="csv">1,0,0,1</data>
</layer>
</map>"#;
    assert!(matches!(
        from_tmx_str(xml),
        Err(TiledParseError::MissingField(field)) if field == "layer.id"
    ));
}

#[test]
fn tmx_data_without_encoding_is_rejected() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.0" orientation="orthogonal" renderorder="right-down"
 width="2" height="2" tilewidth="16" tileheight="16" infinite="0">
<layer id="1" name="Ground" width="2" height="2">
    <data>3,1,0,2</data>
</layer>
</map>"#;
    assert!(matches!(
        from_tmx_str(xml),
        Err(TiledParseError::MissingField(field)) if field == "layer.encoding"
    ));
}

// ── Fix 3: derive tile_count/columns from image dimensions ───────────────

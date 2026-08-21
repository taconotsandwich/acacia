use base64::Engine as _;

// A 4×4 tile map where the border is filled (gid=1) and interior is empty (gid=0).
// Row-major: [1,1,1,1, 1,0,0,1, 1,0,0,1, 1,1,1,1]
pub(super) const BORDER_DATA: [u32; 16] = [1, 1, 1, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 1, 1, 1];

pub(super) const TMJ_MINIMAL_CSV: &str = r#"{
    "version": "1.10", "tiledversion": "1.10.0",
    "orientation": "orthogonal",
    "renderorder": "right-down",
    "width": 4,
    "height": 4,
    "tilewidth": 16,
    "tileheight": 16,
    "infinite": false,
    "tilesets": [],
    "layers": [
        {
            "type": "tilelayer",
            "id": 1,
            "name": "Ground",
            "width": 4,
            "height": 4,
            "opacity": 1.0,
            "visible": true,
            "encoding": "csv", "data": [1,1,1,1,1,0,0,1,1,0,0,1,1,1,1,1]
        }
    ]
}"#;

pub(super) const TMX_MINIMAL_CSV: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
 width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
<layer id="1" name="Ground" width="4" height="4">
    <data encoding="csv">1,1,1,1,1,0,0,1,1,0,0,1,1,1,1,1</data>
</layer>
</map>"#;

pub(super) fn make_base64_zlib() -> String {
    let bytes: Vec<u8> = BORDER_DATA.iter().flat_map(|&g| g.to_le_bytes()).collect();
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut encoder, &bytes).unwrap();
    let compressed = encoder.finish().unwrap();
    base64::engine::general_purpose::STANDARD.encode(&compressed)
}

pub(super) fn make_base64_gzip() -> String {
    let bytes: Vec<u8> = BORDER_DATA.iter().flat_map(|&g| g.to_le_bytes()).collect();
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut encoder, &bytes).unwrap();
    let compressed = encoder.finish().unwrap();
    base64::engine::general_purpose::STANDARD.encode(&compressed)
}

pub(super) fn make_base64_zstd() -> String {
    let bytes: Vec<u8> = BORDER_DATA.iter().flat_map(|&g| g.to_le_bytes()).collect();
    let compressed = zstd::stream::encode_all(bytes.as_slice(), 0).unwrap();
    base64::engine::general_purpose::STANDARD.encode(&compressed)
}

pub(super) fn make_base64_raw() -> String {
    let bytes: Vec<u8> = BORDER_DATA.iter().flat_map(|&g| g.to_le_bytes()).collect();
    base64::engine::general_purpose::STANDARD.encode(&bytes)
}

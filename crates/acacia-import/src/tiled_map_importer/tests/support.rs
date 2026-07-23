use super::*;

pub(super) fn make_temp_dir() -> PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-tiled-test-{id}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

pub(super) fn write_solid_png(path: &std::path::Path, w: u32, h: u32, color: [u8; 4]) {
    let pixels: Vec<u8> = (0..w * h).flat_map(|_| color).collect();
    let mut buf = Vec::new();
    image::codecs::png::PngEncoder::new(&mut buf)
        .write_image(&pixels, w, h, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    fs::write(path, &buf).expect("write png");
}

pub(super) fn make_ctx(
    source: &std::path::Path,
    cache_dir: &std::path::Path,
) -> ImportExecuteRequest {
    let asset_id = AssetId::new();
    let mut ctx = crate::test_support::execute_request(
        asset_id,
        source.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    ctx.target = ImportTarget::default();
    ctx
}

pub(super) const TMJ_TWO_TILE_LAYERS: &str = r#"{
        "version": "1.10", "tiledversion": "1.10.0",
        "orientation": "orthogonal",
        "renderorder": "right-down",
        "width": 4,
        "height": 4,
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
        "layers": [
            {
                "type": "tilelayer",
                "id": 1,
                "name": "ground",
                "width": 4,
                "height": 4,
                "encoding": "csv", "data": [1,1,1,1,1,0,0,1,1,0,0,1,1,1,1,1]
            },
            {
                "type": "tilelayer",
                "id": 2,
                "name": "decor",
                "width": 4,
                "height": 4,
                "encoding": "csv", "data": [0,0,0,0,0,2,2,0,0,2,2,0,0,0,0,0]
            }
        ]
    }"#;

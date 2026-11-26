use super::*;
use acacia_asset::ImportExecuteRequest;
use acacia_core::AssetId;

fn make_ctx(cache_dir: &Path, source: &Path) -> ImportExecuteRequest {
    acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy(),
        cache_dir.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
    )
}

fn temp() -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "tile-data-importer-test-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&p).expect("mkdir tempdir");
    p
}

#[test]
fn passes_through_canonical_tile_data() {
    let asset_dir = temp();
    let cache_dir = temp();
    let source = asset_dir.join("grid.tile-data");
    let bounds = acacia_tilemap::RectInt::new(glam::IVec2::new(-1, 2), glam::IVec2::new(3, 1));
    let bytes = acacia_tilemap::TileData::new(
        bounds,
        vec![
            acacia_tilemap::TileCell::new(0),
            acacia_tilemap::TileCell::EMPTY,
            acacia_tilemap::TileCell::transformed(7, true, false, true),
        ],
    )
    .expect("three cells fill a 3x1 rectangle")
    .to_bytes()
    .unwrap();
    fs::write(&source, &bytes).expect("write source");

    let ctx = make_ctx(&cache_dir, &source);
    let result = match TileDataImporter.execute(&ctx, &mut ()) {
        Ok(r) => r,
        Err(err) => panic!("import failed: {err}"),
    };
    let output = &result.outputs[0];

    assert_eq!(output.type_name, "acacia.tilemap.tiledata");
    let cached = fs::read(&output.output_path).expect("read cache");
    assert_eq!(cached, bytes);

    let _ = fs::remove_dir_all(&asset_dir);
    let _ = fs::remove_dir_all(&cache_dir);
}

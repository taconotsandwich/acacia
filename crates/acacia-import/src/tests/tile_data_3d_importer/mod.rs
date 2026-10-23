use super::*;
use acacia_asset::ImportExecuteRequest;
use acacia_core::AssetId;
use acacia_tilemap::tilemap3d::{CellOrientation, TileCell3D};
use glam::IVec3;

fn make_ctx(cache_dir: &Path, source: &Path) -> ImportExecuteRequest {
    crate::test_support::execute_request(
        AssetId::new(),
        source.to_string_lossy(),
        cache_dir.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
    )
}

fn temp() -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "tile-data-3d-importer-test-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&p).expect("mkdir tempdir");
    p
}

#[test]
fn passes_through_canonical_tile_data_3d() {
    let asset_dir = temp();
    let cache_dir = temp();
    let source = asset_dir.join("grid.tile-data-3d");
    let mut tile_data = TileData3D::new();
    for (cell, id) in [(IVec3::new(-1, 0, 2), 1), (IVec3::new(17, -3, 0), 4)] {
        tile_data
            .set_tile(cell, TileCell3D::new(id, CellOrientation::IDENTITY))
            .expect("the cell is in range");
    }
    let bytes = tile_data.to_bytes();
    fs::write(&source, &bytes).expect("write source");

    let ctx = make_ctx(&cache_dir, &source);
    let result = match TileData3DImporter.execute(&ctx, &mut ()) {
        Ok(r) => r,
        Err(err) => panic!("import failed: {err}"),
    };
    let output = &result.outputs[0];

    assert_eq!(output.type_name, "acacia.tilemap.tiledata3d");
    let cached = fs::read(&output.output_path).expect("read cache");
    assert_eq!(cached, bytes);

    let _ = fs::remove_dir_all(&asset_dir);
    let _ = fs::remove_dir_all(&cache_dir);
}

#[test]
fn rejects_a_payload_that_is_not_tile_data_3d() {
    let asset_dir = temp();
    let cache_dir = temp();
    let source = asset_dir.join("broken.tile-data-3d");
    fs::write(&source, b"not a tile-data-3d payload").expect("write source");

    let ctx = make_ctx(&cache_dir, &source);
    let error = match TileData3DImporter.execute(&ctx, &mut ()) {
        Ok(_) => panic!("malformed bytes must not import"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("invalid tile-data-3d file"), "{error}");
    assert!(
        !Path::new(&ctx.output_path(ctx.asset_id())).exists(),
        "a rejected payload leaves no cache output"
    );

    let _ = fs::remove_dir_all(&asset_dir);
    let _ = fs::remove_dir_all(&cache_dir);
}

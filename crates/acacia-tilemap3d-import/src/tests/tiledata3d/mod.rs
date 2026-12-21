use std::fs;
use std::path::Path;

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_core::AssetId;
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed_data::{TypedDataImporter, UnavailableTypedData};
use acacia_tilemap::tilemap3d::{CellOrientation, TileCell3D, TileData3D};

use crate::tiledata3d::{TILE_DATA_3D_TYPE_NAME, TileData3DImporter};

fn execute(
    importer: Option<TileData3DImporter>,
    context: &ImportExecuteRequest,
) -> Result<ImportResult, AssetRegistryError> {
    let text = fs::read_to_string(context.source_path())?;
    let source = AcaciaDataSource::parse(context.source_path(), &text)?;
    match importer {
        Some(importer) => importer.execute(context, source),
        None => UnavailableTypedData {
            type_name: TILE_DATA_3D_TYPE_NAME,
            package: "acacia-tilemap3d",
        }
        .execute(context, source),
    }
}

#[test]
fn tile_data3d_source_bakes_runtime_payload_without_changing_cells() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("cells.acaciadata");
    let mut data = TileData3D::new();
    data.set_tile(
        glam::IVec3::new(-17, 2, 31),
        TileCell3D::new(7, CellOrientation::new(17).unwrap()),
    )
    .unwrap();
    let text = data.to_source().unwrap();
    fs::write(&source, &text).unwrap();
    let context = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = execute(Some(TileData3DImporter), &context).unwrap();
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, TILE_DATA_3D_TYPE_NAME);
    let baked = fs::read(&result.outputs[0].output_path).unwrap();
    assert_ne!(baked, text.as_bytes());
    assert_eq!(
        acacia_tilemap::engine::tilemap3d::tile_data_3d_from_bytes(&baked).unwrap(),
        data
    );
    assert_eq!(fs::read_to_string(source).unwrap(), text);
}

#[test]
fn tile_data3d_source_rejects_invalid_cells_and_disabled_package_without_output() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("cells.acaciadata");
    fs::write(&source, TileData3D::new().to_source().unwrap()).unwrap();
    let context = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let error = execute(None, &context).unwrap_err();
    assert!(error.to_string().contains("requires engine package acacia-tilemap3d"));
    assert!(!Path::new(&context.output_path(context.asset_id())).exists());
    fs::write(&source, "type = \"acacia.tilemap.tiledata3d\"\nbounds_min = [0, 0, 0]\nbounds_size = [1, 1, 1]\n[[chunks]]\nkey = [0, 0, 0]\ncells = [[0, 7, 24]]\n").unwrap();
    let error = execute(Some(TileData3DImporter), &context).unwrap_err();
    assert!(error.to_string().contains("orientation 24"), "{error}");
    assert!(!Path::new(&context.output_path(context.asset_id())).exists());
    fs::write(
        &source,
        acacia_tilemap::engine::tilemap3d::tile_data_3d_to_bytes(&TileData3D::new()).unwrap(),
    )
    .unwrap();
    assert!(execute(Some(TileData3DImporter), &context).is_err());
    assert!(!Path::new(&context.output_path(context.asset_id())).exists());
}

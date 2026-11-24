use super::*;
use acacia_core::AssetId;

#[test]
fn mesh_importer_copies_bytes_typed_as_mesh() {
    let dir = std::env::temp_dir().join(format!("acacia-mesh-imp-{}", std::process::id()));
    let cache = dir.join("cache");
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("cube.mesh");
    let bytes = b"encoded-mesh-bytes".to_vec();
    fs::write(&source, &bytes).unwrap();

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = MeshImporter.execute(&ctx, &mut ()).expect("import");
    assert_eq!(result.outputs[0].type_name, "acacia.mesh.mesh");
    assert_eq!(fs::read(&result.outputs[0].output_path).unwrap(), bytes);

    fs::remove_dir_all(&dir).ok();
}

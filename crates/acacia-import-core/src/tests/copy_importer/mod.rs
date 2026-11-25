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
        "copy-importer-test-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&p).expect("mkdir tempdir");
    p
}

#[test]
fn copied_text_and_binary_files_keep_core_types() {
    let importer = CopyImporter::default();
    let asset_dir = temp();
    let cache_dir = temp();
    for (file_name, expected_type) in [
        ("notes.txt", "acacia.loader.text"),
        ("config.json", "acacia.loader.text"),
        ("CONFIG.JSON", "acacia.loader.text"),
        ("font.woff2", "acacia.loader.bytes"),
    ] {
        let source = asset_dir.join(file_name);
        fs::write(&source, b"payload").expect("write source");
        let ctx = make_ctx(&cache_dir, &source);
        let result = importer.execute(&ctx, &mut ()).expect("import");
        assert_eq!(result.outputs[0].type_name, expected_type);
    }
}

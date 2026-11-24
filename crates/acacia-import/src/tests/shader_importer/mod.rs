use super::*;
use acacia_core::AssetId;

fn make_temp_dir() -> std::path::PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-shader-test-{}", id));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn extensions_contains_wgsl() {
    let importer = ShaderImporter;
    assert_eq!(importer.metadata().extensions, &["wgsl"]);
}

#[test]
fn import_copies_wgsl_to_cache() {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_file = source_dir.join("test.wgsl");
    let shader_src = "@vertex fn vs_main() -> @builtin(position) vec4f { return vec4f(0.0); }";
    fs::write(&source_file, shader_src).expect("write source");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let result = ShaderImporter
        .execute(&ctx, &mut ())
        .expect("import should succeed");

    assert!(result.outputs[0].output_path.ends_with(".acaciadata"));
    let cached = fs::read_to_string(&result.outputs[0].output_path).expect("read cached file");
    assert_eq!(cached, shader_src);

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_rejects_empty_shader() {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_file = source_dir.join("empty.wgsl");
    fs::write(&source_file, "   ").expect("write source");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );

    let result = ShaderImporter.execute(&ctx, &mut ());
    assert!(result.is_err(), "empty shader should fail");

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

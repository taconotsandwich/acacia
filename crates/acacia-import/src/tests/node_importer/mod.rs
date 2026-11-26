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
        "node-importer-test-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&p).expect("mkdir tempdir");
    p
}

#[test]
fn packs_acacia_source_and_tags_node() {
    let asset_dir = temp();
    let cache_dir = temp();
    let source = asset_dir.join("player.acacia");
    let toml = b"[node_file]\nid = \"00000000-0000-0000-0000-000000000000\"\nname = \"fixture\"\nformat_version = 1\n\n[[node]]\nid = \"00000000-0000-0000-0000-000000000001\"\nname = \"Root\"\ndimension = \"2d\"\n";
    fs::write(&source, toml).expect("write source");

    let ctx = make_ctx(&cache_dir, &source);
    let result = match NodeImporter.execute(&ctx, &mut ()) {
        Ok(r) => r,
        Err(err) => panic!("import failed: {err}"),
    };
    let output = &result.outputs[0];

    assert_eq!(output.type_name, "acacia.node.nodeasset");
    let cached = fs::read(&output.output_path).expect("read cache");
    let packed = acacia_node::binary::read_binary(&cached).expect("read packed node");
    assert_eq!(packed.header.id, uuid::Uuid::nil());

    let _ = fs::remove_dir_all(&asset_dir);
    let _ = fs::remove_dir_all(&cache_dir);
}

#[test]
fn declares_acacia_extension() {
    let importer = NodeImporter;
    assert_eq!(importer.metadata().extensions, &["acacia"]);
}

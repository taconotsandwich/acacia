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

fn temp() -> crate::test_dir::TestDir {
    crate::test_dir::TestDir::new("node-importer-test-")
}

#[test]
fn packs_acacia_source_and_tags_node() {
    let asset_dir = temp();
    let cache_dir = temp();
    let source = asset_dir.join("player.acacia");
    let toml = format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000000"
name = "fixture"
format_version = {node_format}

[[node]]
id = "00000000-0000-0000-0000-000000000001"
name = "Root"
dimension = "2d"

[node.refs.1]
type_id = "7"
fixed = [1, 2, 3, 4]
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    );
    fs::write(&source, toml).expect("write source");

    let ctx = make_ctx(&cache_dir, &source);
    let result = match NodeImporter.execute(&ctx, &mut ()) {
        Ok(r) => r,
        Err(err) => panic!("import failed: {err}"),
    };
    let output = &result.outputs[0];

    assert_eq!(output.type_name, "acacia.node.nodeasset");
    let cached = fs::read(&output.output_path).expect("read cache");
    let packed = acacia_node::binary::read::read_binary(&cached).expect("read packed node");
    assert_eq!(packed.header.id, uuid::Uuid::nil());
    let references = &packed.nodes[0].refs;
    assert_eq!(references.len(), 1);
    let reference = references.get(1).unwrap();
    assert_eq!(reference.type_id(), 7);
    assert_eq!(reference.fixed(), [1, 2, 3, 4]);
}

#[test]
fn declares_acacia_extension() {
    let importer = NodeImporter;
    assert_eq!(importer.metadata().extensions, &["acacia"]);
}

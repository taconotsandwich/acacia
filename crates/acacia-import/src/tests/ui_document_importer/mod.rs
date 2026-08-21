use super::*;
use acacia_asset::ImportExecuteRequest;
use acacia_core::AssetId;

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
        "ui-document-importer-test-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&p).expect("mkdir tempdir");
    p
}

#[test]
fn passes_through_html_bytes_and_tags_uidocument() {
    let asset_dir = temp();
    let cache_dir = temp();
    let source = asset_dir.join("ui.html");
    let html = b"<html><body><div id=\"root\">hi</div></body></html>";
    fs::write(&source, html).expect("write source");

    let ctx = make_ctx(&cache_dir, &source);
    let result = match UIDocumentImporter.execute(&ctx) {
        Ok(r) => r,
        Err(err) => panic!("import failed: {err}"),
    };
    let output = &result.outputs[0];

    assert_eq!(output.type_name, "acacia.uicore.uidocument");
    let cached = fs::read(&output.output_path).expect("read cache");
    assert_eq!(cached.as_slice(), html);

    let _ = fs::remove_dir_all(&asset_dir);
    let _ = fs::remove_dir_all(&cache_dir);
}

#[test]
fn declares_html_extension() {
    let importer = UIDocumentImporter;
    assert_eq!(importer.metadata().extensions, &["html"]);
}

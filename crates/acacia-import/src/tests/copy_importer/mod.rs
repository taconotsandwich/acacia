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
        "copy-importer-test-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&p).expect("mkdir tempdir");
    p
}

#[test]
fn copied_text_and_binary_files_keep_core_types() {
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
        let result = CopyImporter.execute(&ctx, &mut ()).expect("import");
        assert_eq!(result.outputs[0].type_name, expected_type);
    }
}

#[cfg(feature = "acacia-ui")]
#[test]
fn copied_fonts_are_validated_typed_and_keep_their_source_id() {
    let asset_dir = temp();
    let cache_dir = temp();
    let bytes = include_bytes!("../../../../acacia-ui-text/fonts/JetBrainsMono-Regular.ttf");
    for name in ["font.ttf", "FONT.OTF"] {
        let source = asset_dir.join(name);
        fs::write(&source, bytes).unwrap();
        let ctx = make_ctx(&cache_dir, &source);
        let result = CopyImporter.execute(&ctx, &mut ()).unwrap();
        assert_eq!(result.outputs[0].type_name, "acacia.uitext.font");
        assert_eq!(result.outputs[0].asset_id, ctx.asset_id());
        fs::write(&source, b"invalid font").unwrap();
        assert!(CopyImporter.execute(&ctx, &mut ()).is_err());
    }
}

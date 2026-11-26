use std::fs;
use std::path::Path;

use acacia_asset::{ImportExecuteRequest, Importer};
use acacia_core::{Asset, AssetId};
use acacia_import_core::copy_importer::{CopyImporter, CopyImporterExtensions};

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

fn importer() -> CopyImporter {
    let mut extensions = CopyImporterExtensions::default();
    crate::register_copy_importer_extensions(&mut extensions);
    CopyImporter::new(extensions)
}

#[test]
fn copied_fonts_are_validated_typed_and_keep_their_source_id() {
    let importer = importer();
    let asset_dir = temp();
    let cache_dir = temp();
    let bytes = include_bytes!("../../../../acacia-ui-text/fonts/JetBrainsMono-Regular.ttf");
    for name in ["font.ttf", "FONT.OTF"] {
        let source = asset_dir.join(name);
        fs::write(&source, bytes).unwrap();
        let ctx = make_ctx(&cache_dir, &source);
        let result = importer.execute(&ctx, &mut ()).unwrap();
        assert_eq!(result.outputs[0].type_name, "acacia.uitext.font");
        assert_eq!(result.outputs[0].asset_id, ctx.asset_id());
        fs::write(&source, b"invalid font").unwrap();
        assert!(importer.execute(&ctx, &mut ()).is_err());
    }
}

#[test]
fn stylesheet_sources_are_discovered_and_load_as_runtime_stylesheets() {
    let importer = importer();
    assert!(
        importer
            .metadata()
            .extensions
            .iter()
            .any(|ext| ext == "css")
    );
    let source_dir = tempfile::tempdir().unwrap();
    let output_dir = tempfile::tempdir().unwrap();
    let source = source_dir.path().join("theme.css");
    let css = b".panel { width: 123px; color: red; }";
    fs::write(&source, css).unwrap();
    let ctx = make_ctx(output_dir.path(), &source);
    let imported = importer.execute(&ctx, &mut ()).unwrap();
    let output = &imported.outputs[0];
    assert_eq!(output.asset_id, ctx.asset_id());
    assert_eq!(
        output.type_name,
        <acacia_ui_core::CascadingStyleSheets as Asset>::TYPE_NAME,
    );
    let bytes = fs::read(&output.output_path).unwrap();
    assert_eq!(bytes, css);
    let mut server = acacia_loader::AssetServer::new();
    server.register_loader(acacia_ui_core::CssLoader);
    let loaded =
        server.load_from_bytes::<acacia_ui_core::CascadingStyleSheets>(output.asset_id, &bytes);
    assert_eq!(loaded.state(), acacia_loader::HandleState::Loaded);
    assert_eq!(loaded.get().unwrap().stylesheet.rules.len(), 1);
}

#[test]
fn linked_stylesheets_are_imported_with_the_runtime_loader_type() {
    let importer = importer();
    let asset_dir = temp();
    let cache_dir = temp();
    let source = asset_dir.join("editor.css");
    let css = b"body { color: white; }";
    fs::write(&source, css).unwrap();
    assert!(
        importer
            .metadata()
            .extensions
            .iter()
            .any(|extension| extension == "css")
    );
    let ctx = make_ctx(&cache_dir, &source);
    let result = importer.execute(&ctx, &mut ()).unwrap();
    assert_eq!(
        result.outputs[0].type_name,
        "acacia.uicore.cascadingstylesheets"
    );
    assert_eq!(result.outputs[0].asset_id, ctx.asset_id());
    assert_eq!(fs::read(ctx.output_path(ctx.asset_id())).unwrap(), css);
    fs::write(&source, [0xff, 0xfe]).unwrap();
    assert!(importer.execute(&ctx, &mut ()).is_err());
}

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

fn temp() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("copy-importer-test-")
        .tempdir()
        .expect("create temp dir")
}

fn importer() -> CopyImporter {
    let mut extensions = CopyImporterExtensions::default();
    crate::register_copy_importer_extensions(&mut extensions);
    CopyImporter::new(extensions)
}

#[test]
fn stylesheet_sources_are_discovered_and_load_as_runtime_stylesheets() {
    let importer = importer();
    assert!(importer.metadata().extensions.iter().any(|ext| ext == "css"));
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
    let loaded = server.load_from_bytes::<acacia_ui_core::CascadingStyleSheets>(output.asset_id, &bytes);
    assert_eq!(loaded.state(), acacia_core::AssetState::Loaded);
    assert_eq!(
        acacia_ui_core::engine::stylesheet(&loaded.get().unwrap()).rules.len(),
        1
    );
}

#[test]
fn linked_stylesheets_are_imported_with_the_runtime_loader_type() {
    let importer = importer();
    let asset = temp();
    let asset_dir = asset.path();
    let cache = temp();
    let cache_dir = cache.path();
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
    let ctx = make_ctx(cache_dir, &source);
    let result = importer.execute(&ctx, &mut ()).unwrap();
    assert_eq!(result.outputs[0].type_name, "acacia.uicore.cascadingstylesheets");
    assert_eq!(result.outputs[0].asset_id, ctx.asset_id());
    assert_eq!(fs::read(ctx.output_path(ctx.asset_id())).unwrap(), css);
    fs::write(&source, [0xff, 0xfe]).unwrap();
    assert!(importer.execute(&ctx, &mut ()).is_err());
}

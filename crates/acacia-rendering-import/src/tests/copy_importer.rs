use std::fs;
use std::path::Path;

use acacia_asset::{ImportExecuteRequest, Importer};
use acacia_core::AssetId;
use acacia_import_core::copy_importer::{CopyImporter, CopyImporterExtensions};

fn make_ctx(cache_dir: &Path, source: &Path) -> ImportExecuteRequest {
    acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy(),
        cache_dir.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
    )
}

fn importer() -> CopyImporter {
    let mut extensions = CopyImporterExtensions::default();
    crate::register_copy_importer_extensions(&mut extensions);
    CopyImporter::new(extensions)
}

#[test]
fn copied_fonts_are_validated_typed_and_keep_their_source_id() {
    let importer = importer();
    let asset = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let bytes = include_bytes!("../../../acacia-text/fonts/JetBrainsMono-Regular.ttf");
    for name in ["font.ttf", "FONT.OTF"] {
        let source = asset.path().join(name);
        fs::write(&source, bytes).unwrap();
        let ctx = make_ctx(cache.path(), &source);
        let result = importer.execute(&ctx, &mut ()).unwrap();
        assert_eq!(result.outputs[0].type_name, "acacia.text.font");
        assert_eq!(result.outputs[0].asset_id, ctx.asset_id());
        fs::write(&source, b"invalid font").unwrap();
        assert!(importer.execute(&ctx, &mut ()).is_err());
    }
}

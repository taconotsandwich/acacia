use std::fs;

use acacia_asset::{AssetKey, ImportRole, ImportTarget};

use crate::import_support;

// The copy importer takes TrueType and OpenType sources only with
// `acacia-ui`, and then imports them as fonts once they parse as a face.
#[test]
fn copy_importer_imports_font_and_cursor_binary_assets() {
    const BYTES: &str = "acacia.loader.bytes";
    const FONT: &str = "acacia.uitext.font";
    let project = tempfile::tempdir().expect("create project directory");
    let asset_dir = project.path().join("assets");
    fs::create_dir(&asset_dir).expect("create asset directory");

    let regular = include_bytes!(
        "../../../acacia-ui-text/src/tests/fixtures/font-face/NotoSerif-Regular.ttf"
    );
    let bold_italic = include_bytes!(
        "../../../acacia-ui-text/src/tests/fixtures/font-face/NotoSerif-BoldItalic.ttf"
    );
    let files = [
        ("empty.cur", b"cursor-bytes".as_slice(), BYTES),
        ("font.eot", b"eot-bytes".as_slice(), BYTES),
        ("font.otf", bold_italic.as_slice(), FONT),
        ("font.ttf", regular.as_slice(), FONT),
        ("font.woff", b"woff-bytes".as_slice(), BYTES),
        ("font.woff2", b"woff2-bytes".as_slice(), BYTES),
    ];

    for (name, bytes, _) in files {
        fs::write(asset_dir.join(name), bytes).expect("write binary source");
    }

    let target = ImportTarget::standard("linux", ImportRole::Client).expect("valid target");
    let service = import_support::import_service(project.path(), target, &["acacia-ui"]);
    let imported = service.import_all().expect("import font/cursor assets");
    assert_eq!(imported.len(), files.len());

    for (name, bytes, type_name) in files {
        let transaction = service.begin().expect("open import transaction");
        let entry = transaction
            .registry()
            .lookup_by_path(&format!("assets/{name}"))
            .unwrap_or_else(|| panic!("registry entry for {name}"));
        assert_eq!(entry.type_name(), type_name);

        let source_key =
            AssetKey::project(format!("assets/{name}")).expect("canonical project source key");
        let record = transaction
            .manifest()
            .get(&source_key)
            .unwrap_or_else(|| panic!("manifest record for {name}"));
        let output = record
            .outputs
            .iter()
            .find(|output| output.asset_id == entry.id() && output.subasset.is_none())
            .unwrap_or_else(|| panic!("primary manifest output for {name}"));
        assert_eq!(output.type_name, type_name);
        assert!(output.dependencies.is_empty());
        let output_path = transaction
            .output_path(entry.id())
            .expect("resolve import output")
            .unwrap_or_else(|| panic!("import output for {name}"));
        assert_eq!(
            fs::read(output_path).unwrap_or_else(|_| panic!("read recorded output for {name}")),
            bytes
        );
    }
}

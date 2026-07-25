#![cfg(feature = "import-worker-fixtures")]

use acacia_asset::{
    ImportStage, ImportTarget, ImporterCatalog, ImporterCatalogEntry, ImporterDeclaration,
    ImporterImplementation, ImporterMetadata, ImporterSettingsSchema,
};
use acacia_import::ImporterCatalogError;

mod support;

fn catalog_entry(id: &str, extension: &str) -> ImporterCatalogEntry {
    ImporterCatalogEntry::new(
        ImporterDeclaration::new(
            ImporterMetadata::new(id, "1", "acacia-core", [extension], ImportStage::Source),
            ImporterSettingsSchema::empty(),
        )
        .unwrap(),
        ImporterImplementation::BuiltIn,
        "acacia-test-engine",
    )
    .unwrap()
}

#[test]
fn public_catalog_is_case_normalized_strict_and_atomic() {
    let project = tempfile::tempdir().unwrap();
    let service = support::import_service(project.path(), ImportTarget::default(), &[]);
    let catalog = service.catalog_snapshot().unwrap();

    assert_eq!(
        catalog
            .default_binding_for_source(std::path::Path::new("assets/example.TXT"))
            .unwrap()
            .importer_id(),
        "copy"
    );
    assert!(catalog
        .default_binding_for_source(std::path::Path::new("assets/example.unknown"))
        .is_err());

    assert!(matches!(
        ImporterCatalog::new(vec![
            catalog_entry("test.new-format", "NEWFMT"),
            catalog_entry("test.collision", "newfmt"),
        ]),
        Err(ImporterCatalogError::DuplicateExtensionOwner { .. })
    ));
    let catalog = ImporterCatalog::new(vec![catalog_entry("test.new-format", "NEWFMT")]).unwrap();
    assert_eq!(catalog.importers().len(), 1);
    assert_eq!(catalog.importers()[0].metadata().id, "test.new-format");
    assert_eq!(catalog.importers()[0].metadata().extensions, ["newfmt"]);
}

#[test]
fn project_service_reimports_when_an_exact_output_disappears() {
    let project = tempfile::tempdir().unwrap();
    let assets = project.path().join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    let source = assets.join("example.TXT");
    std::fs::write(&source, b"compiled content").unwrap();

    let service = support::import_service(project.path(), ImportTarget::default(), &[]);
    let first = service.import_file(&source).unwrap();
    assert!(first.executed);
    assert_eq!(first.importer_id, "copy");
    assert_eq!(first.artifacts.len(), 1);
    let output_path = first.artifacts[0].output_path.clone();
    assert_eq!(
        first.artifacts[0].object_sha256,
        acacia_asset::hash_bytes(b"compiled content")
    );
    assert_eq!(std::fs::read(&output_path).unwrap(), b"compiled content");

    let skipped = service.import_file(&source).unwrap();
    assert!(skipped.is_skipped());

    std::fs::remove_file(&output_path).unwrap();
    let restored = service.import_file(&source).unwrap();
    assert!(restored.executed);
    let restored_path = service
        .begin()
        .unwrap()
        .output_path(restored.asset_id)
        .unwrap()
        .expect("restored output");
    assert_eq!(restored_path, output_path);
    assert_eq!(
        restored.artifacts[0].object_sha256,
        first.artifacts[0].object_sha256
    );
    assert_eq!(std::fs::read(restored_path).unwrap(), b"compiled content");
}

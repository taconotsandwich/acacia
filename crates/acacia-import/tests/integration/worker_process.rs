#[cfg(feature = "acacia-import-aseprite")]
use std::path::Path;

use acacia_asset::{ImportTarget, ProjectImportStore};

use crate::support;

#[test]
fn project_service_imports_copy_source_through_worker() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        r#"
[project]
name = "worker-copy"

[engine]
version = "test-engine"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    let assets = project.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    let source = assets.join("message.txt");
    std::fs::write(&source, b"process-backed import").unwrap();

    let target = ImportTarget::default();
    let import_service = support::import_service(project.path(), target.clone(), &[]);
    let outcome = import_service.import_file(&source).unwrap();
    let store = ProjectImportStore::open(project.path()).unwrap();
    let output = store
        .output_path(&target, outcome.asset_id)
        .unwrap()
        .unwrap();
    assert_eq!(std::fs::read(output).unwrap(), b"process-backed import");
}

#[cfg(feature = "acacia-import-aseprite")]
#[test]
fn aseprite_catalog_owner_requires_the_aseprite_package() {
    let target = ImportTarget::default();

    let without_aseprite = tempfile::tempdir().unwrap();
    std::fs::write(
        without_aseprite.path().join("acacia.toml"),
        r#"
[project]
name = "without-aseprite"

[engine]
version = "test-engine"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    let core_service = support::import_service(without_aseprite.path(), target.clone(), &[]);
    let core_catalog = core_service.catalog_snapshot().unwrap();
    assert!(
        core_catalog
            .default_binding_for_source(Path::new("hero.ase"))
            .is_err()
    );
    assert!(
        core_catalog
            .default_binding_for_source(Path::new("hero.aseprite"))
            .is_err()
    );

    let with_aseprite = tempfile::tempdir().unwrap();
    std::fs::write(
        with_aseprite.path().join("acacia.toml"),
        r#"
[project]
name = "with-aseprite"

[engine]
version = "test-engine"

[engine.packages]
enabled = ["acacia-import-aseprite"]
"#,
    )
    .unwrap();
    let aseprite_service =
        support::import_service(with_aseprite.path(), target, &["acacia-import-aseprite"]);
    let aseprite_catalog = aseprite_service.catalog_snapshot().unwrap();
    for source in ["hero.ase", "hero.aseprite"] {
        let binding = aseprite_catalog
            .default_binding_for_source(Path::new(source))
            .expect("Aseprite package owns both native extensions");
        let metadata = aseprite_catalog
            .importers()
            .iter()
            .find(|entry| entry.metadata().id == binding.importer_id())
            .expect("Aseprite binding resolves to catalog metadata")
            .metadata();
        assert_eq!(metadata.id, "aseprite");
        assert_eq!(metadata.package, "acacia-import-aseprite");
    }
}

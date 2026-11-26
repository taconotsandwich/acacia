use std::path::Path;

use acacia_asset::ImportTarget;

use crate::import_support;

#[test]
fn aseprite_catalog_owner_requires_the_aseprite_package() {
    let target = ImportTarget::default();

    let without_aseprite = tempfile::tempdir().expect("create project directory");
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
    .expect("write project manifest");
    let core_service = import_support::import_service(without_aseprite.path(), target.clone(), &[]);
    let core_catalog = core_service.catalog_snapshot().expect("catalog snapshot");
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

    let with_aseprite = tempfile::tempdir().expect("create project directory");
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
    .expect("write project manifest");
    let aseprite_service =
        import_support::import_service(with_aseprite.path(), target, &["acacia-import-aseprite"]);
    let aseprite_catalog = aseprite_service
        .catalog_snapshot()
        .expect("catalog snapshot");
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

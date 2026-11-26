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

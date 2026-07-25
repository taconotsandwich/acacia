#![cfg(feature = "import-worker-fixtures")]

use std::process::{Command, Stdio};

use acacia_asset::{ImportTarget, ImporterCatalog};
use acacia_import::{start_import_worker_fixture, WorkerPoolConfig};
use acacia_import_protocol::{
    read_worker_frame, read_worker_hello, write_coordinator_frame, CoordinatorFrame, SessionToken,
    WorkerFrame, WorkerInitialization,
};

mod support;

#[test]
fn worker_authenticates_as_a_distinct_process_and_shuts_down() {
    let token = SessionToken::new([11; 32]);
    let mut child = Command::new(support::fixture_worker_path())
        .env("ACACIA_IMPORT_WORKER_SESSION_TOKEN", token.to_hex())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let child_id = child.id();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();

    let hello = read_worker_hello(&mut stdout).unwrap();
    hello.validate(&token, child_id).unwrap();
    assert_ne!(hello.pid, std::process::id());

    let initialization = WorkerInitialization::new(
        "test-engine",
        ImportTarget::default(),
        vec!["acacia-core".to_string()],
        Vec::new(),
    )
    .unwrap();
    write_coordinator_frame(
        &mut stdin,
        &CoordinatorFrame::Initialize(initialization.clone()),
    )
    .unwrap();
    let ready = match read_worker_frame(&mut stdout).unwrap() {
        WorkerFrame::Ready(ready) => ready,
        other => panic!("worker did not become ready: {other:?}"),
    };
    ready.validate_catalog_provenance(&initialization).unwrap();
    assert_eq!(
        ready.catalog(),
        &ImporterCatalog::new(ready.catalog().importers().to_vec()).unwrap()
    );

    write_coordinator_frame(&mut stdin, &CoordinatorFrame::Shutdown).unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn project_pipeline_imports_copy_source_through_worker() {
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
    let registry = support::importer_registry(target, &[]);
    let mut pipeline = registry.into_pipeline(project.path());
    pipeline.load_state().unwrap();
    let outcome = pipeline.import_file(&source).unwrap();
    let output = pipeline.output_path(outcome.asset_id).unwrap().unwrap();
    assert_eq!(std::fs::read(output).unwrap(), b"process-backed import");
    pipeline.save_state().unwrap();
}

#[test]
fn invalid_explicit_fixture_worker_path_is_a_hard_startup_failure() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        r#"
[project]
name = "missing-worker"

[engine]
version = "test-engine"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    let missing = project.path().join("missing-import-worker");
    let initialization = WorkerInitialization::new(
        "test-engine",
        ImportTarget::default(),
        vec!["acacia-core".to_string()],
        Vec::new(),
    )
    .unwrap();
    let failure =
        match start_import_worker_fixture(&missing, &initialization, WorkerPoolConfig::default()) {
            Ok(_) => panic!("missing explicit worker must reject project importer preparation"),
            Err(failure) => failure,
        };
    assert!(failure.to_string().contains(&missing.display().to_string()));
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
    let core_registry = support::importer_registry(target.clone(), &[]);
    assert!(core_registry
        .resolve(std::path::Path::new("hero.ase"))
        .is_err());
    assert!(core_registry
        .resolve(std::path::Path::new("hero.aseprite"))
        .is_err());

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
    let aseprite_registry = support::importer_registry(target, &["acacia-import-aseprite"]);
    for source in ["hero.ase", "hero.aseprite"] {
        let metadata = aseprite_registry
            .resolve(std::path::Path::new(source))
            .expect("Aseprite package owns both native extensions")
            .metadata();
        assert_eq!(metadata.id, "aseprite");
        assert_eq!(metadata.package, "acacia-import-aseprite");
    }
}

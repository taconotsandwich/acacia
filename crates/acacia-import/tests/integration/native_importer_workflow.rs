use acacia_asset::{AssetKey, ImportTarget, ImporterImplementation};
use acacia_import::{
    ArtifactChangeKind, HostPluginRole, ImportFailureKind, ImportFailurePhase, ProjectImportService,
};

use crate::support;

#[test]
fn project_native_importer_runs_through_the_project_service() {
    let project = tempfile::tempdir().unwrap();
    let project_root = project.path().canonicalize().unwrap();
    let asset_dir = project_root.join("assets");
    std::fs::create_dir_all(&asset_dir).unwrap();

    let source = asset_dir.join("sample.nwf");
    let additional_input = asset_dir.join("sample.nwf.meta");
    std::fs::write(&source, b"source-bytes").unwrap();
    std::fs::write(&additional_input, b"metadata-bytes").unwrap();

    write_project_manifest(&project_root);
    let target = ImportTarget::default();

    let service = support::project_import_service(&project_root, HostPluginRole::Client, &target);
    assert_native_workflow_is_the_extension_owner(&service, &source);

    let first = service.import_file(&source).unwrap();
    assert!(first.executed);
    assert_eq!(first.importer_id, "test.native-workflow");
    assert_eq!(first.artifacts.len(), 1);
    assert_eq!(first.artifacts[0].kind, ArtifactChangeKind::Added);
    assert_eq!(
        std::fs::read(&first.artifacts[0].output_path).unwrap(),
        b"source-bytes"
    );

    let source_key = AssetKey::project("sample.nwf").unwrap();
    let record = service
        .begin()
        .unwrap()
        .manifest()
        .get(&source_key)
        .cloned()
        .unwrap();
    assert_eq!(
        record.action.importer().importer_id(),
        "test.native-workflow"
    );
    assert_eq!(record.action.importer().algorithm_version(), "1");
    let worker_pid = record
        .action
        .importer()
        .action_variant()
        .strip_prefix("native-workflow:")
        .and_then(|value| value.split_once(':'))
        .and_then(|(pid, _)| pid.parse::<u32>().ok())
        .expect("native importer action variant must carry the worker pid");
    assert_ne!(worker_pid, std::process::id());
    assert_eq!(
        record.action.importer().package_identity(),
        "native-importer-workflow"
    );
    assert_eq!(record.action.importer().engine_identity(), "0.1.0");
    assert!(matches!(
        record.action.importer().implementation(),
        ImporterImplementation::Native { .. }
    ));
    assert_eq!(record.action.source_inputs().len(), 1);
    assert_eq!(
        record.action.source_inputs()[0].source_key(),
        &AssetKey::project("sample.nwf.meta").unwrap()
    );
    assert!(
        record
            .action
            .source_inputs()
            .iter()
            .all(|input| input.content_sha256().is_some())
    );

    let second = service.import_file(&source).unwrap();
    assert!(second.is_skipped());
    assert_eq!(second.importer_id, "test.native-workflow");
    assert_eq!(second.artifacts.len(), 1);
    assert_eq!(second.artifacts[0].kind, ArtifactChangeKind::Unchanged);
}

#[test]
fn native_importer_abort_terminates_the_worker_without_a_retry() {
    let project = tempfile::tempdir().unwrap();
    let project_root = project.path().canonicalize().unwrap();
    let asset_dir = project_root.join("assets");
    std::fs::create_dir_all(&asset_dir).unwrap();
    let source = asset_dir.join("abort.nwf");
    std::fs::write(&source, b"abort-worker").unwrap();
    std::fs::write(asset_dir.join("abort.nwf.meta"), b"metadata").unwrap();
    let healthy = asset_dir.join("healthy.nwf");
    std::fs::write(&healthy, b"healthy-source").unwrap();
    std::fs::write(asset_dir.join("healthy.nwf.meta"), b"metadata").unwrap();
    write_project_manifest(&project_root);

    let target = ImportTarget::default();
    let service = support::project_import_service(&project_root, HostPluginRole::Client, &target);
    let failure = service.import_file(&source).unwrap_err();
    assert_eq!(failure.phase(), ImportFailurePhase::Execution);
    assert_eq!(failure.kind(), ImportFailureKind::ImporterUnavailable);
    assert!(
        service
            .begin()
            .unwrap()
            .manifest()
            .get(&AssetKey::project("abort.nwf").unwrap())
            .is_none()
    );

    let replacement = service.import_file(&healthy).unwrap();
    assert!(replacement.executed);
    assert_eq!(
        std::fs::read(&replacement.artifacts[0].output_path).unwrap(),
        b"healthy-source"
    );
}

fn write_project_manifest(project_root: &std::path::Path) {
    let fixture_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("native-importer-workflow");
    let plugin_dir = project_root.join("plugins/workflow");
    std::fs::create_dir_all(plugin_dir.join("src")).unwrap();
    let mut cargo: toml::Table =
        toml::from_str(&std::fs::read_to_string(fixture_dir.join("Cargo.toml")).unwrap()).unwrap();
    cargo.remove("workspace");
    for (_, dependency) in cargo["dependencies"].as_table_mut().unwrap().iter_mut() {
        let path = fixture_dir
            .join(dependency["path"].as_str().unwrap())
            .canonicalize()
            .unwrap();
        dependency["path"] = toml::Value::String(path.to_str().unwrap().to_owned());
    }
    std::fs::write(
        plugin_dir.join("Cargo.toml"),
        toml::to_string(&cargo).unwrap(),
    )
    .unwrap();
    std::fs::copy(
        fixture_dir.join("src/lib.rs"),
        plugin_dir.join("src/lib.rs"),
    )
    .unwrap();
    acacia_project::cargo_workspace::write_default(project_root, &["plugins/workflow"]).unwrap();
    std::fs::write(
        project_root.join("acacia.toml"),
        "[project]\nname = \"native-workflow-test\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins.workflow]\npath = \"plugins/workflow\"\nimporters = true\n",
    )
    .unwrap();
}

fn assert_native_workflow_is_the_extension_owner(
    service: &ProjectImportService,
    source: &std::path::Path,
) {
    let catalog = service.catalog_snapshot().unwrap();
    let binding = catalog.default_binding_for_source(source).unwrap();
    assert_eq!(binding.importer_id(), "test.native-workflow");
}

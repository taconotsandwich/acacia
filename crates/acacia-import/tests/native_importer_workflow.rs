use acacia_asset::{AssetKey, ImportTarget, ImporterImplementation};
use acacia_import::{
    project_importer_registry, ArtifactChangeKind, HostPluginRole, ImporterRegistry,
};
use acacia_project::manifest::ProjectManifest;

#[test]
fn project_native_importer_runs_through_the_strict_catalog_and_pipeline() {
    let project = tempfile::tempdir().unwrap();
    let project_root = project.path().canonicalize().unwrap();
    let asset_dir = project_root.join("assets");
    std::fs::create_dir_all(&asset_dir).unwrap();

    let source = asset_dir.join("sample.nwf");
    let additional_input = asset_dir.join("sample.nwf.meta");
    std::fs::write(&source, b"source-bytes").unwrap();
    std::fs::write(&additional_input, b"metadata-bytes").unwrap();

    let fixture_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("native-importer-workflow");
    let manifest = ProjectManifest::from_toml(&format!(
        "[project]\nname = \"native-workflow-test\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins.workflow]\npath = '{}'\nimporters = true\n",
        fixture_dir.display()
    ))
    .unwrap();
    let target = ImportTarget::default();

    let registry =
        project_importer_registry(&project_root, &manifest, HostPluginRole::Client, |_| false)
            .unwrap();
    assert_native_workflow_is_the_extension_owner(&registry, &source);

    let mut pipeline = registry.into_pipeline_with_target(&project_root, target.clone());
    let first = pipeline.import_file(&source).unwrap();
    assert!(first.executed);
    assert_eq!(first.importer_id, "test.native-workflow");
    assert_eq!(first.artifacts.len(), 1);
    assert_eq!(first.artifacts[0].kind, ArtifactChangeKind::Added);
    assert_eq!(
        std::fs::read(&first.artifacts[0].output_path).unwrap(),
        b"source-bytes"
    );

    let source_key = AssetKey::project("sample.nwf").unwrap();
    let record = pipeline.manifest().get(&source_key).unwrap();
    assert_eq!(
        record.action.importer().importer_id(),
        "test.native-workflow"
    );
    assert_eq!(record.action.importer().algorithm_version(), "1");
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
    assert!(record
        .action
        .source_inputs()
        .iter()
        .all(|input| input.content_sha256().is_some()));

    let second = pipeline.import_file(&source).unwrap();
    assert!(second.is_skipped());
    assert_eq!(second.importer_id, "test.native-workflow");
    assert_eq!(second.artifacts.len(), 1);
    assert_eq!(second.artifacts[0].kind, ArtifactChangeKind::Unchanged);
}

fn assert_native_workflow_is_the_extension_owner(
    registry: &ImporterRegistry,
    source: &std::path::Path,
) {
    let importer = registry.resolve(source).unwrap();
    assert_eq!(importer.metadata().id, "test.native-workflow");
}

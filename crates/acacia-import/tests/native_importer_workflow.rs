use acacia_asset::PlatformProfile;
use acacia_import::{
    project_importer_registry, ArtifactChangeKind, HostPluginRole, ImporterRegistry,
};
use acacia_project::manifest::ProjectManifest;

#[test]
fn project_native_importer_runs_through_the_strict_catalog_and_pipeline() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    let cache_dir = project.path().join(".acacia-cache").join("imports");
    std::fs::create_dir_all(&asset_dir).unwrap();

    let source = asset_dir.join("sample.nwf");
    let fingerprint_input = asset_dir.join("sample.nwf.fingerprint");
    std::fs::write(&source, b"source-bytes").unwrap();
    std::fs::write(&fingerprint_input, b"fingerprint-bytes").unwrap();

    let fixture_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("native-importer-workflow");
    let manifest = ProjectManifest::from_toml(&format!(
        "[project]\nname = \"native-workflow-test\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins.workflow]\npath = '{}'\nimporters = true\n",
        fixture_dir.display()
    ))
    .unwrap();
    let profile = PlatformProfile::default();

    let registry = project_importer_registry(
        project.path(),
        &manifest,
        profile.clone(),
        HostPluginRole::Client,
        |_| false,
    )
    .unwrap();
    assert_native_workflow_is_the_extension_owner(&registry, &source);

    let mut pipeline = registry.into_pipeline_with_profile(&asset_dir, &cache_dir, profile.clone());
    let first = pipeline.import_file(&source).unwrap();
    assert!(first.executed);
    assert_eq!(first.importer_id, "test.native-workflow");
    assert_eq!(first.artifacts.len(), 1);
    assert_eq!(first.artifacts[0].kind, ArtifactChangeKind::Added);
    assert_eq!(
        std::fs::read(&first.artifacts[0].output_path).unwrap(),
        b"source-bytes|fingerprint-bytes"
    );

    let record = pipeline
        .manifest()
        .get_for_profile("assets/sample.nwf", &profile.name)
        .unwrap();
    assert_eq!(record.importer_id, "test.native-workflow");
    assert_eq!(record.algorithm_version, "1");
    assert_eq!(record.fingerprint_inputs.len(), 2);
    assert_eq!(record.fingerprint_inputs[0].path, source.to_string_lossy());
    assert_eq!(
        record.fingerprint_inputs[1].path,
        fingerprint_input.to_string_lossy()
    );
    assert!(record
        .fingerprint_inputs
        .iter()
        .all(|input| input.content_hash.is_some()));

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

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_asset::{
    hash_file, AssetKey, AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest,
    ImportExecuteRequest, ImportResult, ImportStage, ImportTarget, Importer,
    ImporterImplementation, ImporterMetadata, ImporterSettings, ImporterSettingsSchema,
};
use acacia_core::AssetId;
use tempfile::TempDir;

use super::test_execute_request;

struct TestImporter;

impl Importer for TestImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test-support",
            "algorithm-7",
            "acacia-import-test-support",
            ["bin"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        unreachable!("request-construction tests do not invoke importer analysis")
    }

    fn execute(
        &self,
        _request: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        unreachable!("request-construction tests do not invoke importer execution")
    }
}

struct RequestFixture {
    _temp: TempDir,
    asset_root: PathBuf,
    output_dir: PathBuf,
    source_path: PathBuf,
    secondary_path: PathBuf,
    missing_path: PathBuf,
    dependency_id: AssetId,
    dependency_reference: String,
    request: ImportAnalyzeRequest,
}

impl RequestFixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let asset_root = temp.path().join("assets");
        let output_dir = temp.path().join("output");
        let source_path = asset_root.join("models/source.bin");
        let secondary_path = asset_root.join("textures/albedo.bin");
        let missing_path = asset_root.join("textures/missing.bin");
        write_fixture(&source_path, b"primary source");
        write_fixture(&secondary_path, b"secondary source");

        let source_id = AssetId::new();
        let dependency_id = AssetId::new();
        let source_key = AssetKey::project("assets/models/source.bin").unwrap();
        let dependency_key = AssetKey::project("assets/materials/example.bin").unwrap();
        let dependency_reference = dependency_key.to_string();
        let request = ImportAnalyzeRequest::new(
            source_id,
            source_key.clone(),
            source_path.to_string_lossy(),
            asset_root.to_string_lossy(),
            ImporterSettings::empty(),
            ImportTarget::default(),
            BTreeMap::from([(source_key, source_id), (dependency_key, dependency_id)]),
        )
        .unwrap();

        Self {
            _temp: temp,
            asset_root,
            output_dir,
            source_path,
            secondary_path,
            missing_path,
            dependency_id,
            dependency_reference,
            request,
        }
    }

    fn execute(&self, analysis: &ImportAnalysis) -> ImportExecuteRequest {
        test_execute_request(&TestImporter, &self.request, analysis, &self.output_dir)
    }
}

fn write_fixture(path: &Path, contents: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

#[test]
fn execute_request_hashes_primary_and_existing_secondary_sources() {
    let fixture = RequestFixture::new();
    let analysis = ImportAnalysis::new("mesh-fast")
        .unwrap()
        .with_source_inputs(vec![fixture.secondary_path.clone()])
        .unwrap();

    let execute = fixture.execute(&analysis);

    assert_eq!(
        execute.identity().primary().content_sha256(),
        &hash_file(&fixture.source_path).unwrap()
    );
    assert_eq!(execute.source_inputs().len(), 1);
    let secondary = &execute.source_inputs()[0];
    assert_eq!(
        secondary.source_key().as_str(),
        "project://assets/textures/albedo.bin"
    );
    assert_eq!(
        secondary.content_sha256(),
        Some(&hash_file(&fixture.secondary_path).unwrap())
    );
    assert!(!secondary.is_claimed());
}

#[test]
fn execute_request_preserves_dependency_references_and_importer_identity() {
    let fixture = RequestFixture::new();
    let analysis = ImportAnalysis::new("mesh-fast")
        .unwrap()
        .with_resolved_asset_references(&fixture.request, [fixture.dependency_reference.clone()])
        .unwrap();

    let execute = fixture.execute(&analysis);

    assert_eq!(execute.asset_dependencies().len(), 1);
    let dependency = &execute.asset_dependencies()[0];
    assert_eq!(dependency.asset_id(), fixture.dependency_id);
    assert_eq!(dependency.object_sha256(), None);
    assert_eq!(
        dependency.references(),
        std::slice::from_ref(&fixture.dependency_reference)
    );
    assert_eq!(
        execute.resolve_asset_reference(&fixture.dependency_reference),
        Some(fixture.dependency_id)
    );

    let importer = execute.importer();
    assert_eq!(importer.importer_id(), "test-support");
    assert_eq!(importer.algorithm_version(), "algorithm-7");
    assert_eq!(importer.action_variant(), "mesh-fast");
    assert_eq!(importer.package_identity(), "acacia-import-test-support");
    assert_eq!(importer.engine_identity(), "acacia-test-engine");
    assert!(matches!(
        importer.implementation(),
        ImporterImplementation::BuiltIn
    ));
}

#[test]
#[should_panic(expected = "must be inside asset root")]
fn execute_request_rejects_secondary_source_outside_asset_root() {
    let fixture = RequestFixture::new();
    let outside = fixture.asset_root.parent().unwrap().join("outside.bin");
    write_fixture(&outside, b"outside");
    let analysis = ImportAnalysis::new("mesh-fast")
        .unwrap()
        .with_source_inputs(vec![outside])
        .unwrap();

    let _ = fixture.execute(&analysis);
}

#[test]
fn execute_request_keeps_missing_claimed_source_unhashed() {
    let fixture = RequestFixture::new();
    assert!(!fixture.missing_path.exists());
    let analysis = ImportAnalysis::new("mesh-fast")
        .unwrap()
        .with_source_inputs(vec![fixture.missing_path.clone()])
        .unwrap()
        .with_claimed_sources(vec![fixture.missing_path.clone()])
        .unwrap();

    let execute = fixture.execute(&analysis);

    assert_eq!(execute.source_inputs().len(), 1);
    let missing = &execute.source_inputs()[0];
    assert_eq!(
        missing.source_key().as_str(),
        "project://assets/textures/missing.bin"
    );
    assert!(missing.is_claimed());
    assert_eq!(missing.content_sha256(), None);
}

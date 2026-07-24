use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportRecord,
    ImportResult, ImportStage, Importer, ImporterMetadata, ImporterSettingsSchema, ManifestOutput,
    ProjectImportStore,
};
use acacia_core::AssetId;
use acacia_import::ImporterRegistry;

struct NodeArtifactImporter;

impl Importer for NodeArtifactImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test-node-artifact",
            "1",
            "acacia-core",
            ["fbx", "glb"],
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
        Ok(ImportAnalysis::new("1")?)
    }

    fn execute(&self, _request: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        panic!("node artifact fixtures publish prepared outputs directly")
    }
}

pub(super) fn publish_node_artifact(
    project_dir: &Path,
    source_path: &str,
    subasset: Option<&str>,
    contents: &[u8],
) -> (AssetId, PathBuf) {
    let target = acacia_asset::ImportTarget::default();
    let mut write = ProjectImportStore::begin_write(project_dir).unwrap();
    let mut importers = ImporterRegistry::new();
    importers.register(NodeArtifactImporter).unwrap();
    let primary_id = importers
        .register_imported_source(write.registry_mut(), source_path, "Node")
        .unwrap();
    let asset_id = match subasset {
        Some(fragment) => write
            .registry_mut()
            .register_generated_subasset(primary_id, fragment, "Node")
            .unwrap(),
        None => primary_id,
    };
    let savepoint = write.begin_savepoint(&target).unwrap();
    let staged = savepoint.output_dir().join(format!("{asset_id}.node"));
    std::fs::write(&staged, contents).unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let prepared_output = prepared.outputs().next().unwrap();
    let output_path = prepared_output.store_path().to_owned();
    let output_hash = prepared_output.sha256().to_owned();
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            source_path: source_path.to_string(),
            importer_id: "test-node-artifact".to_string(),
            algorithm_version: "1".to_string(),
            input_fingerprint: "test-fingerprint".to_string(),
            fingerprint_inputs: Vec::new(),
            dependency_snapshots: Vec::new(),
            outputs: vec![ManifestOutput {
                asset_id,
                subasset: subasset.map(str::to_string),
                type_name: "Node".to_string(),
                output_path,
                output_hash,
                dependencies: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    let store = write.commit().unwrap();
    let committed = store.output_path(&target, asset_id).unwrap().unwrap();
    (asset_id, committed)
}

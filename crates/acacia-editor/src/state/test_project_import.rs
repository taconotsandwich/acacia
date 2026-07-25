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
    let mut importers = ImporterRegistry::new("test-engine").expect("construct importer registry");
    importers
        .register(
            NodeArtifactImporter,
            acacia_asset::ImporterImplementation::BuiltIn,
        )
        .unwrap();
    let primary_id = importers
        .register_imported_source(write.registry_mut(), source_path, "Node")
        .unwrap();
    let asset_id = subasset
        .map(|fragment| {
            write
                .registry_mut()
                .register_generated_subasset(primary_id, fragment, "Node")
                .unwrap()
        })
        .unwrap_or(primary_id);
    let savepoint = write.begin_savepoint().unwrap();
    let primary_staged = savepoint.output_dir().join(format!("{primary_id}.node"));
    std::fs::write(&primary_staged, contents).unwrap();
    let mut staged_paths = vec![primary_staged];
    if asset_id != primary_id {
        let subasset_staged = savepoint.output_dir().join(format!("{asset_id}.node"));
        std::fs::write(&subasset_staged, contents).unwrap();
        staged_paths.push(subasset_staged);
    }
    let prepared = savepoint.prepare(&staged_paths).unwrap();
    let object_sha256 = prepared
        .outputs()
        .map(|output| output.object_sha256().clone())
        .collect::<Vec<_>>();
    let mut outputs = vec![ManifestOutput {
        asset_id: primary_id,
        subasset: None,
        type_name: "Node".to_string(),
        object_sha256: object_sha256[0].clone(),
        dependencies: Vec::new(),
    }];
    if let Some(fragment) = subasset {
        outputs.push(ManifestOutput {
            asset_id,
            subasset: Some(fragment.to_string()),
            type_name: "Node".to_string(),
            object_sha256: object_sha256[1].clone(),
            dependencies: Vec::new(),
        });
    }
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action: acacia_asset::ImportActionIdentity::new(
                acacia_asset::ImportPrimaryInput::new(
                    primary_id,
                    acacia_asset::AssetKey::project(source_path).unwrap(),
                    acacia_asset::hash_bytes(contents),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                acacia_asset::ImporterSettings::empty(),
                target.clone(),
                acacia_asset::ImporterActionIdentity::new(
                    "test-node-artifact",
                    "1",
                    "1",
                    "acacia-core",
                    "test-engine",
                    acacia_asset::ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs,
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    let store = write.commit().unwrap();
    let committed = store.output_path(&target, asset_id).unwrap().unwrap();
    (asset_id, committed)
}

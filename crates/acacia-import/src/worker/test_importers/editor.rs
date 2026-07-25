use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};

use super::{source_metadata, PACKAGE_EDITOR_DEPENDENCY, PACKAGE_EDITOR_LIFECYCLE};

pub(super) struct EditorDependencyImporter;

impl Importer for EditorDependencyImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test-editor-dependency",
            "v1",
            PACKAGE_EDITOR_DEPENDENCY,
            ["watchmodel"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let asset_root = Path::new(request.asset_root());
        let shared = asset_root.join("shared.bin");
        let missing_claimed = asset_root.join("missing.claimed");
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(vec![shared, missing_claimed.clone()])?
            .with_claimed_sources(vec![missing_claimed])?)
    }

    fn execute(&self, _request: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        Err(AssetRegistryError::Import(
            "editor dependency fixture is analysis-only".to_string(),
        ))
    }
}

pub(super) struct EditorLifecycleImporter;

impl Importer for EditorLifecycleImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata(
            "test-editor-lifecycle",
            PACKAGE_EDITOR_LIFECYCLE,
            &["lifecycletest"],
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let sidecar = Path::new(request.source_path()).with_extension("lifecycletest.sidecar");
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(vec![sidecar.clone()])?
            .with_claimed_sources(vec![sidecar])?)
    }

    fn execute(&self, request: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let output_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(request.source_path(), &output_path)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "LifecycleAsset",
            output_path,
            Vec::new(),
        ))
    }
}

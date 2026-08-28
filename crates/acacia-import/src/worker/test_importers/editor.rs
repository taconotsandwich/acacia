use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest,
    ImportProgressSink, ImportResult, ImportStage, Importer, ImporterMetadata,
};

use super::{
    source_metadata, PACKAGE_EDITOR_DEPENDENCY, PACKAGE_EDITOR_LIFECYCLE, PACKAGE_SELECTION_GRAPH,
};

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
        let analysis = ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(vec![shared, missing_claimed.clone()])?;
        if Path::new(request.source_path())
            .file_name()
            .and_then(|name| name.to_str())
            == Some("first.watchmodel")
        {
            Ok(analysis.with_claimed_sources(vec![missing_claimed])?)
        } else {
            Ok(analysis)
        }
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        copy_primary_output(request, "EditorDependencyAsset")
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

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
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

pub(super) struct SelectionClaimOwnerImporter;

impl Importer for SelectionClaimOwnerImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata(
            "test-selection-claim-owner",
            PACKAGE_SELECTION_GRAPH,
            &["selectowner"],
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let mode = fs::read(request.source_path())?;
        if mode == b"release" {
            return Ok(ImportAnalysis::new(self.metadata().algorithm_version)?);
        }
        let shared = Path::new(request.asset_root()).join(if mode == b"claim auxiliary" {
            "shared.auxiliary"
        } else {
            "shared.txt"
        });
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(vec![shared.clone()])?
            .with_claimed_sources(vec![shared])?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        copy_primary_output(request, "SelectionOwnerAsset")
    }
}

pub(super) struct SelectionOrdinaryConsumerImporter;

impl Importer for SelectionOrdinaryConsumerImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata(
            "test-selection-ordinary-consumer",
            PACKAGE_SELECTION_GRAPH,
            &["selectconsumer"],
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let mode = fs::read(request.source_path())?;
        let (shared_path, shared_reference) = if mode == b"asset-dependency-auxiliary" {
            (
                Path::new(request.asset_root()).join("shared.auxiliary"),
                Some("project://assets/shared.auxiliary"),
            )
        } else {
            (
                Path::new(request.asset_root()).join("shared.txt"),
                (mode == b"asset-dependency").then_some("project://assets/shared.txt"),
            )
        };
        let analysis = ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(vec![shared_path])?;
        if let Some(reference) = shared_reference {
            return Ok(analysis.with_resolved_asset_references(request, [reference])?);
        }
        Ok(analysis)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        copy_primary_output(request, "SelectionConsumerAsset")
    }
}

fn copy_primary_output(
    request: &ImportExecuteRequest,
    type_name: &str,
) -> Result<ImportResult, AssetRegistryError> {
    let output_path = request.output_path(request.asset_id());
    if let Some(parent) = Path::new(&output_path).parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(request.source_path(), &output_path)?;
    Ok(ImportResult::single(
        request.asset_id(),
        type_name,
        output_path,
        Vec::new(),
    ))
}

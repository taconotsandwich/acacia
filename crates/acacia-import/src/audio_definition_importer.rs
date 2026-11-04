use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata, ImporterSettingsSchema,
};
use acacia_audio::SourceGraphDefinition;
use acacia_core::Asset;
use std::{fs, path::Path};

pub enum AudioDefinitionImporter {
    SourceGraph,
}

impl AudioDefinitionImporter {
    fn read(&self, path: &str) -> Result<SourceGraphDefinition, AssetRegistryError> {
        let source = fs::read_to_string(path)?;
        let graph = toml::from_str::<SourceGraphDefinition>(&source)
            .map_err(|error| AssetRegistryError::Import(format!("{path}: {error}")))?;
        graph
            .validate_structure()
            .map_err(|error| AssetRegistryError::Import(format!("{path}: {error}")))?;
        Ok(graph)
    }
}

impl Importer for AudioDefinitionImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "audiosourcegraph",
            "validated-binary-audio-definition",
            "acacia-audio",
            ["audiosourcegraph"],
            ImportStage::Source,
        )
    }
    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let mut graph = self.read(request.source_path())?;
        let analysis = ImportAnalysis::new(self.metadata().algorithm_version)?;
        Ok(analysis.with_resolved_asset_references(
            request,
            graph
                .asset_references_mut()
                .into_iter()
                .map(|reference| reference.clone()),
        )?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let mut graph = self.read(request.source_path())?;
        for clip in graph.asset_references_mut() {
            let id = request.resolve_asset_reference(clip).ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "{}: unresolved graph audio asset '{clip}'",
                    request.source_path()
                ))
            })?;
            *clip = id.to_string();
        }
        let value = acacia_binary::to_value(&graph)
            .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
        let bytes = acacia_binary::binary_value::encode(&value)
            .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
        let output = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output, bytes)?;
        Ok(ImportResult::single(
            request.asset_id(),
            SourceGraphDefinition::TYPE_NAME,
            output,
            request
                .asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

#[cfg(test)]
#[path = "tests/audio_source_graph_importer.rs"]
mod source_graph_tests;

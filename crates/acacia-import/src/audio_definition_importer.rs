use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata, ImporterSettingsSchema,
};
use acacia_audio::{AudioEventDefinition, SnapshotData, SourceGraphDefinition};
use acacia_core::Asset;
use std::{fs, path::Path};

pub enum AudioDefinitionImporter {
    Event,
    Snapshot,
    SourceGraph,
}

enum AudioDefinition {
    Event(Box<AudioEventDefinition>),
    Snapshot(SnapshotData),
    SourceGraph(SourceGraphDefinition),
}

impl AudioDefinitionImporter {
    fn read(&self, path: &str) -> Result<AudioDefinition, AssetRegistryError> {
        let source = fs::read_to_string(path)?;
        let parsed = match self {
            Self::Event => toml::from_str::<AudioEventDefinition>(&source)
                .map(|event| AudioDefinition::Event(Box::new(event))),
            Self::Snapshot => {
                toml::from_str::<SnapshotData>(&source).map(AudioDefinition::Snapshot)
            }
            Self::SourceGraph => {
                toml::from_str::<SourceGraphDefinition>(&source).map(AudioDefinition::SourceGraph)
            }
        }
        .map_err(|error| AssetRegistryError::Import(format!("{path}: {error}")))?;
        let validation = match &parsed {
            AudioDefinition::Event(event) => event.validate().map_err(|error| error.to_string()),
            AudioDefinition::Snapshot(snapshot) => {
                snapshot.validate().map_err(|error| error.to_string())
            }
            AudioDefinition::SourceGraph(graph) => graph
                .validate_structure()
                .map(|_| ())
                .map_err(|error| error.to_string()),
        };
        validation.map_err(|error| AssetRegistryError::Import(format!("{path}: {error}")))?;
        Ok(parsed)
    }
}

impl Importer for AudioDefinitionImporter {
    fn metadata(&self) -> ImporterMetadata {
        let kind = match self {
            Self::Event => "audioevent",
            Self::Snapshot => "audiosnapshot",
            Self::SourceGraph => "audiosourcegraph",
        };
        ImporterMetadata::new(
            kind,
            "validated-binary-audio-definition",
            "acacia-audio",
            [kind],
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
        let mut definition = self.read(request.source_path())?;
        let analysis = ImportAnalysis::new(self.metadata().algorithm_version)?;
        match &mut definition {
            AudioDefinition::Event(event) => Ok(analysis.with_resolved_asset_references(
                request,
                event
                    .asset_references_mut()
                    .into_iter()
                    .map(|reference| reference.clone()),
            )?),
            AudioDefinition::Snapshot(_) => Ok(analysis),
            AudioDefinition::SourceGraph(graph) => Ok(analysis.with_resolved_asset_references(
                request,
                graph
                    .asset_references_mut()
                    .into_iter()
                    .map(|reference| reference.clone()),
            )?),
        }
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let mut definition = self.read(request.source_path())?;
        let (type_name, value) = match &mut definition {
            AudioDefinition::Event(event) => {
                for clip in event.asset_references_mut() {
                    let id = request.resolve_asset_reference(clip).ok_or_else(|| {
                        AssetRegistryError::Import(format!(
                            "{}: unresolved event audio asset '{clip}'",
                            request.source_path()
                        ))
                    })?;
                    *clip = id.to_string();
                }
                (
                    AudioEventDefinition::TYPE_NAME,
                    acacia_binary::to_value(event),
                )
            }
            AudioDefinition::Snapshot(snapshot) => {
                (SnapshotData::TYPE_NAME, acacia_binary::to_value(snapshot))
            }
            AudioDefinition::SourceGraph(graph) => {
                for clip in graph.asset_references_mut() {
                    let id = request.resolve_asset_reference(clip).ok_or_else(|| {
                        AssetRegistryError::Import(format!(
                            "{}: unresolved graph audio asset '{clip}'",
                            request.source_path()
                        ))
                    })?;
                    *clip = id.to_string();
                }
                (
                    SourceGraphDefinition::TYPE_NAME,
                    acacia_binary::to_value(graph),
                )
            }
        };
        let value = value.map_err(|error| AssetRegistryError::Import(error.to_string()))?;
        let bytes = acacia_binary::binary_value::encode(&value)
            .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
        let output = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output, bytes)?;
        Ok(ImportResult::single(
            request.asset_id(),
            type_name,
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
#[path = "tests/audio_definition_importer.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/audio_source_graph_importer.rs"]
mod source_graph_tests;

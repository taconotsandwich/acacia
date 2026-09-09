use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest,
    ImportProgressSink, ImportResult, ImportStage, Importer, ImporterMetadata,
};

use super::{
    PACKAGE_AGGREGATE_ORDER, PACKAGE_DEPENDENCY_CHAIN, PACKAGE_DEPENDENCY_CYCLE, source_metadata,
};

fn dependency_analysis(
    request: &ImportAnalyzeRequest,
    action_variant: String,
    dependency_reference: Option<&str>,
) -> Result<ImportAnalysis, AssetRegistryError> {
    let analysis = ImportAnalysis::new(action_variant)?;
    match dependency_reference {
        Some(reference) => Ok(analysis.with_resolved_asset_references(request, [reference])?),
        None => Ok(analysis),
    }
}

fn source_file_name(source_path: &str) -> Result<&str, AssetRegistryError> {
    Path::new(source_path)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AssetRegistryError::Import("test source has no file name".to_string()))
}

pub(super) struct AggregateOrderImporter;

impl AggregateOrderImporter {
    pub(super) fn new() -> Self {
        Self
    }
}

impl Importer for AggregateOrderImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test-aggregate-order",
            "v1",
            PACKAGE_AGGREGATE_ORDER,
            ["order"],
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
        let dependency = aggregate_order_dependency(source_file_name(request.source_path())?)?;
        dependency_analysis(request, self.metadata().algorithm_version, dependency)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(request.source_path());
        let file_name = source_file_name(request.source_path())?;
        let dependency = aggregate_order_dependency(file_name)?
            .map(|reference| required_asset_reference(request, reference))
            .transpose()?;
        let upstream = || fs::read(Path::new(request.asset_root()).join("z-upstream.order"));
        let payload = match file_name {
            "z-upstream.order" => fs::read(source)?,
            "b-middle.order" => [b"middle:".as_slice(), upstream()?.as_slice()].concat(),
            "a-downstream.order" => {
                let middle = [b"middle:".as_slice(), upstream()?.as_slice()].concat();
                [b"downstream:".as_slice(), middle.as_slice()].concat()
            }
            _ => unreachable!("aggregate-order dependency validation rejected source"),
        };

        let output_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &payload)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "AggregateOrderAsset",
            output_path,
            dependency.into_iter().collect(),
        ))
    }
}

fn aggregate_order_dependency(file_name: &str) -> Result<Option<&'static str>, AssetRegistryError> {
    match file_name {
        "z-upstream.order" => Ok(None),
        "b-middle.order" => Ok(Some("project://assets/z-upstream.order")),
        "a-downstream.order" => Ok(Some("project://assets/b-middle.order")),
        other => Err(AssetRegistryError::Import(format!(
            "unexpected aggregate-order source: {other}"
        ))),
    }
}

pub(super) struct DependencyChainImporter;

impl DependencyChainImporter {
    pub(super) fn new() -> Self {
        Self
    }
}

impl Importer for DependencyChainImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata(
            "test-dependency-chain",
            PACKAGE_DEPENDENCY_CHAIN,
            &["chain"],
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let dependency = dependency_chain_dependency(source_file_name(request.source_path())?)?;
        dependency_analysis(request, self.metadata().algorithm_version, dependency)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let file_name = source_file_name(request.source_path())?;
        let dependency = dependency_chain_dependency(file_name)?
            .map(|reference| required_asset_reference(request, reference))
            .transpose()?;
        let input = match dependency {
            Some(id) => request.read_asset_dependency(id)?,
            None => dependency_leaf_value(request)?,
        };
        let payload = match file_name {
            "c-leaf.chain" => input,
            "b-middle.chain" => [b"middle:".as_slice(), input.as_slice()].concat(),
            "a-root.chain" => [b"root:".as_slice(), input.as_slice()].concat(),
            _ => unreachable!("dependency-chain validation rejected source"),
        };

        let output_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &payload)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "ChainAsset",
            output_path,
            dependency.into_iter().collect(),
        ))
    }
}

fn dependency_chain_dependency(
    file_name: &str,
) -> Result<Option<&'static str>, AssetRegistryError> {
    match file_name {
        "c-leaf.chain" => Ok(None),
        "b-middle.chain" => Ok(Some("project://assets/c-leaf.chain")),
        "a-root.chain" => Ok(Some("project://assets/b-middle.chain")),
        other => Err(AssetRegistryError::Import(format!(
            "unexpected dependency-chain source: {other}"
        ))),
    }
}

pub(super) struct DependencyCycleImporter;

impl DependencyCycleImporter {
    pub(super) fn new() -> Self {
        Self
    }
}

impl Importer for DependencyCycleImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata(
            "test-dependency-cycle",
            PACKAGE_DEPENDENCY_CYCLE,
            &["cycle"],
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let dependency = dependency_cycle_reference(source_file_name(request.source_path())?)?;
        dependency_analysis(request, self.metadata().algorithm_version, Some(dependency))
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(request.source_path());
        let file_name = source_file_name(request.source_path())?;
        let dependency = required_asset_reference(request, dependency_cycle_reference(file_name)?)?;
        let payload = fs::read(source)?;
        let output_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &payload)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "CycleAsset",
            output_path,
            vec![dependency],
        ))
    }
}

fn dependency_cycle_reference(file_name: &str) -> Result<&'static str, AssetRegistryError> {
    match file_name {
        "a-first.cycle" => Ok("project://assets/z-last.cycle"),
        "z-last.cycle" => Ok("project://assets/a-first.cycle"),
        other => Err(AssetRegistryError::Import(format!(
            "unexpected dependency-cycle source: {other}"
        ))),
    }
}

fn dependency_leaf_value(request: &ImportExecuteRequest) -> Result<Vec<u8>, AssetRegistryError> {
    let bytes = fs::read(Path::new(request.asset_root()).join("c-leaf.chain"))?;
    if bytes.starts_with(b"same:") {
        Ok(b"same".to_vec())
    } else {
        Ok(bytes)
    }
}

fn required_asset_reference(
    request: &ImportExecuteRequest,
    reference: &str,
) -> Result<acacia_core::AssetId, AssetRegistryError> {
    request.resolve_asset_reference(reference).ok_or_else(|| {
        AssetRegistryError::Import(format!("test dependency did not resolve: {reference}"))
    })
}

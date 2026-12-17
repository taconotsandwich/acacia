//! `.acacia` node/prefab importer.
//!
//! Source format is an authored UTF-8 ACND TOML document. Import converts it to
//! the sole packed-node runtime representation and tags the catalog entry with
//! the `Node` type so `World.Spawn(AssetRef<NodeAsset>)` can resolve prefabs by
//! path without carrying source parsing into the player.
//!
//! Authored components are keyed by name; players decode only descriptor-id
//! keys. Import rewrites every component into the descriptor-id form against
//! the [`authoring_components`](crate::authoring_components) registry, so the
//! packed node loads in any player as is. A component no compiled engine
//! package registers fails the import.

use std::fs;
use std::path::Path;

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata};

pub const NODE_IMPORTER_ALGORITHM: &str = "binary-node-descriptor-components";

pub struct NodeImporter;

impl Importer for NodeImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "node",
            NODE_IMPORTER_ALGORITHM,
            "acacia-core",
            ["acacia"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &acacia_asset::ImportAnalyzeRequest,
    ) -> Result<acacia_asset::ImportAnalysis, AssetRegistryError> {
        Ok(acacia_asset::ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(ctx.source_path());

        let output_path_str = ctx.output_path(ctx.asset_id());
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let source_text = fs::read_to_string(source)?;
        let node = acacia_node::parse_node_file(&source_text)
            .map_err(|error| AssetRegistryError::Import(format!("failed to parse '{}': {error}", ctx.source_path())))?;
        let authoring = crate::authoring_components();
        let (node, issues) = acacia_node::canonicalize_node_components(&node, authoring.registry());
        if !issues.is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "failed to resolve the components of '{}': {}",
                ctx.source_path(),
                issues.join("; ")
            )));
        }
        let bytes = acacia_node::binary::write::write_binary(&node)
            .map_err(|error| AssetRegistryError::Import(format!("failed to pack '{}': {error}", ctx.source_path())))?;
        fs::write(&output_path, &bytes)?;

        Ok(ImportResult::single(
            ctx.asset_id(),
            <acacia_node::NodeAsset as acacia_core::Asset>::TYPE_NAME,
            output_path.to_string_lossy().to_string(),
            ctx.asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

#[cfg(test)]
#[path = "tests/node_importer/mod.rs"]
mod tests;

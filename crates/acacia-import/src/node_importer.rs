//! `.acacia` node/prefab importer.
//!
//! Source format is an authored UTF-8 ACND TOML document. Import converts it to
//! the sole packed-node runtime representation and tags the catalog entry with
//! the `Node` type so `World.Spawn(AssetRef<NodeAsset>)` can resolve prefabs by
//! path without carrying source parsing into the player.

use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};

pub const NODE_IMPORTER_ALGORITHM: &str = "binary-node";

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
        Ok(acacia_asset::ImportAnalysis::new(
            self.metadata().algorithm_version,
        )?)
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(ctx.source_path());

        let output_path_str = ctx.output_path(ctx.asset_id());
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let source_text = fs::read_to_string(source)?;
        let node = acacia_node::parse_node_file(&source_text).map_err(|error| {
            AssetRegistryError::Import(format!("failed to parse '{}': {error}", ctx.source_path()))
        })?;
        let bytes = acacia_node::binary::write_binary(&node).map_err(|error| {
            AssetRegistryError::Import(format!("failed to pack '{}': {error}", ctx.source_path()))
        })?;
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
mod tests {
    use super::*;
    use acacia_asset::ImportExecuteRequest;
    use acacia_core::AssetId;

    fn make_ctx(cache_dir: &Path, source: &Path) -> ImportExecuteRequest {
        crate::test_support::execute_request(
            AssetId::new(),
            source.to_string_lossy(),
            cache_dir.to_string_lossy(),
            acacia_asset::ImporterSettings::empty(),
        )
    }

    fn temp() -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "node-importer-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&p).expect("mkdir tempdir");
        p
    }

    #[test]
    fn packs_acacia_source_and_tags_node() {
        let asset_dir = temp();
        let cache_dir = temp();
        let source = asset_dir.join("player.acacia");
        let toml = b"[node_file]\nid = \"00000000-0000-0000-0000-000000000000\"\nname = \"fixture\"\nformat_version = 1\n\n[[node]]\nid = \"00000000-0000-0000-0000-000000000001\"\nname = \"Root\"\ndimension = \"2d\"\n";
        fs::write(&source, toml).expect("write source");

        let ctx = make_ctx(&cache_dir, &source);
        let result = match NodeImporter.execute(&ctx) {
            Ok(r) => r,
            Err(err) => panic!("import failed: {err}"),
        };
        let output = &result.outputs[0];

        assert_eq!(output.type_name, "acacia.node.nodeasset");
        let cached = fs::read(&output.output_path).expect("read cache");
        let packed = acacia_node::binary::read_binary(&cached).expect("read packed node");
        assert_eq!(packed.header.id, uuid::Uuid::nil());

        let _ = fs::remove_dir_all(&asset_dir);
        let _ = fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn declares_acacia_extension() {
        let importer = NodeImporter;
        assert_eq!(importer.metadata().extensions, &["acacia"]);
    }
}

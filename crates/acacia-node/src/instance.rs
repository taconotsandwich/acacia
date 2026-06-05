use acacia_core::Entity;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::file::NodeFile;

/// Component attached to node instance roots, tracking the authored source node path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeInstance {
    pub source_path: String,
}

/// Source-node metadata for each runtime entity materialized from a node asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeInstanceSource {
    pub source_path: String,
    pub source_node: Uuid,
    pub instance_root: Entity,
}

/// Wrapper type for loading node files through the asset system.
#[derive(Clone, Debug)]
pub struct NodeAsset(pub NodeFile);
impl acacia_core::Resource for NodeAsset {}
impl acacia_core::Asset for NodeAsset {}

/// Loader for node files (TOML format).
pub struct NodeAssetLoader;

impl acacia_loader::AssetLoader for NodeAssetLoader {
    type Asset = NodeAsset;

    fn load(
        &self,
        bytes: &[u8],
        _ctx: &mut acacia_loader::LoadContext,
    ) -> Result<NodeAsset, acacia_loader::AssetError> {
        let content = String::from_utf8(bytes.to_vec())
            .map_err(|e| acacia_loader::AssetError::Deserialize(e.to_string()))?;
        let tree = crate::load::parse_node_file(&content)
            .map_err(|e| acacia_loader::AssetError::Deserialize(e.to_string()))?;
        Ok(NodeAsset(tree))
    }

    fn extensions(&self) -> &[&str] {
        &["acacia"]
    }
}

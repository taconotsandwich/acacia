use alloc::string::{String, ToString};

use acacia_core::{AssetId, ComponentTypeId, Entity};
use acacia_ecs::World;
use uuid::Uuid;

use crate::file::NodeFile;

/// Component attached to node instance roots, tracking the authored source node path.
#[derive(Debug, Clone, PartialEq, acacia_ecs::Component)]
pub struct NodeInstance {
    pub source_path: String,
}

/// Source-node metadata for each runtime entity materialized from a node asset.
/// A clone of the instance points `instance_root` at the copy of the root.
#[derive(Debug, Clone, PartialEq, acacia_ecs::Component)]
pub struct NodeInstanceSource {
    pub asset_id: Option<AssetId>,
    pub source_path: String,
    pub source_node: Uuid,
    #[entities]
    pub instance_root: Entity,
}

impl NodeInstance {
    pub fn register(world: &mut World) -> ComponentTypeId {
        world.register_component::<Self>("NodeInstance")
    }
}

impl NodeInstanceSource {
    pub fn register(world: &mut World) -> ComponentTypeId {
        world.register_component::<Self>("NodeInstanceSource")
    }
}

/// A node hierarchy in the asset catalog, which a script spawns into its world.
#[derive(Clone, Debug)]
pub struct NodeAsset(pub(crate) NodeFile);
impl acacia_core::Resource for NodeAsset {}
impl acacia_core::Asset for NodeAsset {
    const TYPE_NAME: &'static str = "acacia.node.nodeasset";
}

/// Loader for importer-emitted packed node assets.
pub struct NodeAssetLoader;

impl acacia_loader::AssetLoader for NodeAssetLoader {
    type Asset = NodeAsset;

    fn load(
        &self,
        bytes: &[u8],
        _ctx: &mut acacia_loader::LoadContext,
    ) -> Result<NodeAsset, acacia_loader::AssetError> {
        let tree = crate::binary::read::read_binary(bytes)
            .map_err(|error| acacia_loader::AssetError::Deserialize(error.to_string()))?;
        Ok(NodeAsset(tree))
    }

    fn extensions(&self) -> &[&str] {
        &["acacia"]
    }
}

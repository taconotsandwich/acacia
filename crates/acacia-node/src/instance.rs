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
#[derive(Debug, Clone, PartialEq, acacia_ecs::Component)]
pub struct NodeInstanceSource {
    pub asset_id: Option<AssetId>,
    pub source_path: String,
    pub source_node: Uuid,
    pub instance_root: Entity,
}

impl NodeInstance {
    pub fn register(world: &mut World) -> ComponentTypeId {
        let id = world.register_clonable_component::<Self>("NodeInstance");
        assert!(
            world.component_registry().get(id).unwrap().clone_behavior == acacia_core::CloneBehavior::Copy,
            "NodeInstance must be clonable from its first registration"
        );
        id
    }
}

impl NodeInstanceSource {
    pub fn register(world: &mut World) -> ComponentTypeId {
        let id = world.register_clonable_component::<Self>("NodeInstanceSource");
        assert!(
            world.component_registry().get(id).unwrap().clone_behavior == acacia_core::CloneBehavior::Copy,
            "NodeInstanceSource must be clonable from its first registration"
        );
        world.register_clone_observer_once(id, remap_cloned_instance_root);
        id
    }
}

fn remap_cloned_instance_root(world: &mut World, _source: Entity, cloned: Entity) {
    let Some(source_root) = world
        .get_component::<NodeInstanceSource>(cloned)
        .map(|source| source.instance_root)
    else {
        return;
    };
    let Some(cloned_root) = world.current_recursive_clone_target(source_root) else {
        return;
    };
    world
        .get_component_mut::<NodeInstanceSource>(cloned)
        .expect("cloned instance source disappeared during clone observation")
        .instance_root = cloned_root;
}

/// Wrapper type for loading node files through the asset system.
#[derive(Clone, Debug)]
pub struct NodeAsset(pub NodeFile);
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
        let tree = crate::binary::read_binary(bytes)
            .map_err(|error| acacia_loader::AssetError::Deserialize(error.to_string()))?;
        Ok(NodeAsset(tree))
    }

    fn extensions(&self) -> &[&str] {
        &["acacia"]
    }
}

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;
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

impl NodeInstance {
    pub fn register(world: &mut World) -> ComponentTypeId {
        let id = world.register_clonable_component::<Self>("NodeInstance");
        assert!(
            world
                .component_registry()
                .get(id)
                .unwrap()
                .clone_fn
                .is_some(),
            "NodeInstance must be clonable from its first registration"
        );
        id
    }
}

impl NodeInstanceSource {
    pub fn register(world: &mut World) -> ComponentTypeId {
        let id = world.register_clonable_component::<Self>("NodeInstanceSource");
        assert!(
            world
                .component_registry()
                .get(id)
                .unwrap()
                .clone_fn
                .is_some(),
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

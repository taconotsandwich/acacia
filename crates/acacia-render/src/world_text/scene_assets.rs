use acacia_core::{Asset, AssetId, ComponentTypeId};
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_node::{NodeComponentRegistry, NodeFile};

use super::TextRenderer;

/// Collect project font asset references required by scenes containing `TextRenderer`.
pub fn collect_world_text_scene_assets(
    world: &World,
    scene: &NodeFile,
    registry: &NodeComponentRegistry,
    _ids: &[AssetId],
) -> Vec<String> {
    let Some(server) = world.get_resource::<AssetServer>() else {
        return Vec::new();
    };
    let uses_text = scene.nodes.iter().any(|node| {
        node.components.iter().any(|(key, value)| {
            acacia_node::file::try_decode_component_payload(key, value)
                .ok()
                .and_then(|payload| registry.get_by_descriptor_id(payload.descriptor_id))
                .is_some_and(|descriptor| descriptor.type_id == ComponentTypeId::of::<TextRenderer>())
        })
    });
    if !uses_text {
        return Vec::new();
    }
    server
        .entry_ids_matching(|entry| entry.type_name == acacia_text::Font::TYPE_NAME)
        .into_iter()
        .map(|id| id.to_string())
        .collect()
}

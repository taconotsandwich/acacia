use acacia_core::Entity;
use acacia_ecs::World;

use super::{NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry};

pub fn network_entity(world: &World, id: NetworkEntityId) -> Option<Entity> {
    resolve_id(
        world.get_resource::<NetworkEntityRegistry>().as_deref(),
        world.get_resource::<NetworkEntityMappings>().as_deref(),
        id,
    )
    .filter(|entity| world.is_alive(*entity))
}

pub(super) fn resolve_id(
    registry: Option<&NetworkEntityRegistry>,
    mappings: Option<&NetworkEntityMappings>,
    id: NetworkEntityId,
) -> Option<Entity> {
    if let Some(entity) = registry.and_then(|registry| registry.local_entity(id)) {
        return Some(entity);
    }
    let mappings = mappings?;
    let mut found = None;
    for peer in mappings.peers() {
        let Some(entity) = mappings.resolve(peer, id) else {
            continue;
        };
        if mappings.inbound_identity(entity) != Some((peer, id)) {
            continue;
        }
        if found.is_some_and(|previous| previous != entity) {
            return None;
        }
        found = Some(entity);
    }
    found
}

#[cfg(test)]
#[path = "../tests/replication/lookup/mod.rs"]
mod tests;

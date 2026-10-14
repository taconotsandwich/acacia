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
mod tests {
    use super::*;
    use crate::core::net::ConnectionId;
    use crate::replication::{InboundEntityDomain, NetworkEntityRegistryDomain};

    #[test]
    fn lookup_hides_reserved_dead_and_ambiguous_inbound_identities() {
        let mut world = World::new();
        world.insert_resource(NetworkEntityMappings::new());
        let id = NetworkEntityId::new(u64::MAX).unwrap();
        let first = world.spawn();
        world
            .resource_mut::<NetworkEntityMappings>()
            .reserve(ConnectionId(7), id, first, InboundEntityDomain::EcsIr)
            .unwrap();
        assert_eq!(network_entity(&world, id), None);
        world
            .resource_mut::<NetworkEntityMappings>()
            .hydrate_reserved(ConnectionId(7), id, InboundEntityDomain::EcsIr)
            .unwrap();
        assert_eq!(network_entity(&world, id), Some(first));
        let second = world.spawn();
        world
            .resource_mut::<NetworkEntityMappings>()
            .insert(ConnectionId(8), id, second, InboundEntityDomain::EcsIr)
            .unwrap();
        assert_eq!(network_entity(&world, id), None);
        world
            .resource_mut::<NetworkEntityMappings>()
            .release_inbound(ConnectionId(8), id, InboundEntityDomain::EcsIr)
            .unwrap();
        world.despawn(first);
        assert_eq!(network_entity(&world, id), None);
    }

    #[test]
    fn authority_lookup_resolves_the_registered_live_entity() {
        let mut world = World::new();
        let entity = world.spawn();
        let mut registry = NetworkEntityRegistry::new();
        registry
            .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [entity])
            .unwrap();
        let id = registry.id_for(entity).unwrap();
        world.insert_resource(registry);
        assert_eq!(network_entity(&world, id), Some(entity));
        world.despawn(entity);
        assert_eq!(network_entity(&world, id), None);
    }
}

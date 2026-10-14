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

use super::*;
use acacia_core::Entity;

use crate::core::net::ConnectionId;

#[test]
fn network_entity_id_rejects_zero_on_the_wire() {
    assert!(crate::core::wire::decode::<NetworkEntityId>(&[0]).is_err());
    assert_eq!(
        crate::core::wire::decode::<NetworkEntityId>(&[7]).unwrap(),
        NetworkEntityId::new(7).unwrap()
    );
}

#[test]
fn allocator_is_monotonic_and_never_returns_zero() {
    let mut allocator = NetworkEntityAllocator::new();
    assert_eq!(allocator.allocate().unwrap().value(), 1);
    assert_eq!(allocator.allocate().unwrap().value(), 2);

    allocator.next = u64::MAX;
    assert!(allocator.can_allocate(1));
    assert_eq!(allocator.allocate().unwrap().value(), u64::MAX);
    assert!(!allocator.can_allocate(1));
    assert_eq!(allocator.allocate(), Err(NetworkEntityError::IdentitySpaceExhausted));
}

#[test]
fn registry_allocates_new_entities_in_stable_local_order() {
    let mut registry = NetworkEntityRegistry::new();
    let high = Entity::new(10, 1);
    let low = Entity::new(2, 1);
    registry
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [high, low])
        .unwrap();
    assert_eq!(registry.id_for(low).unwrap().value(), 1);
    assert_eq!(registry.id_for(high).unwrap().value(), 2);

    registry
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [high])
        .unwrap();
    let replacement = Entity::new(2, 2);
    registry
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [high, replacement])
        .unwrap();
    assert_eq!(registry.id_for(replacement).unwrap().value(), 3);
    assert_eq!(registry.id_for(high).unwrap().value(), 2);
    assert_eq!(registry.id_for(low), None);
    assert_eq!(registry.local_entity(NetworkEntityId::new(1).unwrap()), None);
    assert_eq!(
        registry.local_entity(NetworkEntityId::new(3).unwrap()),
        Some(replacement)
    );
}

#[test]
fn registry_replacement_has_a_distinct_instance_even_when_ids_repeat() {
    let entity = Entity::new(1, 1);
    let mut first = NetworkEntityRegistry::new();
    let mut replacement = NetworkEntityRegistry::new();
    first
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [entity])
        .unwrap();
    replacement
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [entity])
        .unwrap();

    assert_eq!(first.id_for(entity), replacement.id_for(entity));
    assert_ne!(first.instance(), replacement.instance());
}

#[test]
fn registry_reconcile_is_atomic_when_identity_space_is_exhausted() {
    let mut registry = NetworkEntityRegistry::new();
    let original = Entity::new(1, 1);
    let replacement = Entity::new(2, 1);
    registry
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [original])
        .unwrap();
    let original_id = registry.id_for(original);
    registry.allocator.next = 0;

    assert_eq!(
        registry.reconcile_domain(NetworkEntityRegistryDomain::Components, [replacement]),
        Err(NetworkEntityError::IdentitySpaceExhausted)
    );
    assert_eq!(registry.id_for(original), original_id);
    assert_eq!(registry.id_for(replacement), None);
}

#[test]
fn registry_domain_reconciliation_keeps_union_identities_stable_and_monotonic() {
    let component_only = Entity::new(1, 1);
    let shared = Entity::new(2, 1);
    let script_only = Entity::new(3, 1);
    let mut registry = NetworkEntityRegistry::new();
    registry
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [component_only, shared])
        .unwrap();
    let component_id = registry.id_for(component_only).unwrap();
    let shared_id = registry.id_for(shared).unwrap();
    registry
        .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [script_only, shared])
        .unwrap();
    let script_id = registry.id_for(script_only).unwrap();
    assert_eq!(registry.id_for(component_only), Some(component_id));
    assert_eq!(registry.id_for(shared), Some(shared_id));
    assert_eq!(registry.len(), 3);

    registry
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [])
        .unwrap();
    assert_eq!(registry.id_for(component_only), None);
    assert_eq!(registry.id_for(shared), Some(shared_id));
    assert_eq!(registry.id_for(script_only), Some(script_id));

    registry
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [shared])
        .unwrap();
    registry
        .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [])
        .unwrap();
    assert_eq!(registry.id_for(shared), Some(shared_id));
    assert_eq!(registry.id_for(script_only), None);
    assert!(registry.domain_contains(NetworkEntityRegistryDomain::Components, shared));
    assert!(!registry.domain_contains(NetworkEntityRegistryDomain::EcsIr, shared));

    registry
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [])
        .unwrap();
    assert!(registry.is_empty());
    registry
        .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [shared])
        .unwrap();
    let replacement_id = registry.id_for(shared).unwrap();
    assert!(replacement_id.value() > script_id.value());
    assert!(replacement_id.value() > shared_id.value());
}

#[test]
fn registry_domain_reconciliation_is_atomic_at_union_capacity() {
    let component_entities = (0..MAX_ACTIVE_NETWORK_ENTITIES)
        .map(|index| Entity::new(index as u32, 1))
        .collect::<Vec<_>>();
    let overflow = Entity::new(MAX_ACTIVE_NETWORK_ENTITIES as u32, 1);
    let mut registry = NetworkEntityRegistry::new();
    registry
        .reconcile_domain(
            NetworkEntityRegistryDomain::Components,
            component_entities.iter().copied(),
        )
        .unwrap();
    let first_id = registry.id_for(component_entities[0]);

    assert_eq!(
        registry.reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [overflow]),
        Err(NetworkEntityError::ActiveEntityLimit)
    );
    assert_eq!(registry.len(), MAX_ACTIVE_NETWORK_ENTITIES);
    assert_eq!(registry.id_for(component_entities[0]), first_id);
    assert_eq!(registry.id_for(overflow), None);
    assert!(!registry.domain_contains(NetworkEntityRegistryDomain::EcsIr, overflow));
}

#[test]
fn mappings_reject_duplicate_network_and_local_identities() {
    let peer = ConnectionId(7);
    let id = NetworkEntityId::new(1).unwrap();
    let mut mappings = NetworkEntityMappings::new();
    let first = Entity::new(1, 1);
    let second = Entity::new(2, 1);
    mappings
        .insert(peer, id, first, InboundEntityDomain::Components)
        .unwrap();

    assert!(matches!(
        mappings.insert(peer, id, second, InboundEntityDomain::Components),
        Err(NetworkEntityError::DuplicateNetworkIdentity { .. })
    ));
    assert!(matches!(
        mappings.insert(
            peer,
            NetworkEntityId::new(2).unwrap(),
            first,
            InboundEntityDomain::Components,
        ),
        Err(NetworkEntityError::DuplicateLocalEntity { .. })
    ));
}

#[test]
fn normal_insert_rejects_local_entity_owned_by_another_peer() {
    let first_peer = ConnectionId(7);
    let second_peer = ConnectionId(8);
    let first_id = NetworkEntityId::new(1).unwrap();
    let second_id = NetworkEntityId::new(2).unwrap();
    let entity = Entity::new(1, 1);
    let mut mappings = NetworkEntityMappings::new();
    mappings
        .insert(first_peer, first_id, entity, InboundEntityDomain::Components)
        .unwrap();
    assert_eq!(
        mappings.insert(second_peer, second_id, entity, InboundEntityDomain::Components,),
        Err(NetworkEntityError::DuplicateLocalEntity {
            peer: first_peer,
            entity,
        })
    );
    assert_eq!(mappings.len(), 1);
    assert!(mappings.pairs(second_peer).is_empty());
}

#[test]
fn mapping_snapshots_are_sorted_by_network_identity() {
    let peer = ConnectionId(7);
    let mut mappings = NetworkEntityMappings::new();
    mappings
        .insert(
            peer,
            NetworkEntityId::new(9).unwrap(),
            Entity::new(1, 1),
            InboundEntityDomain::Components,
        )
        .unwrap();
    mappings
        .insert(
            peer,
            NetworkEntityId::new(2).unwrap(),
            Entity::new(2, 1),
            InboundEntityDomain::Components,
        )
        .unwrap();

    assert_eq!(
        mappings
            .pairs(peer)
            .into_iter()
            .map(|(network_id, _)| network_id.value())
            .collect::<Vec<_>>(),
        vec![2, 9]
    );
}

#[test]
fn peer_snapshots_are_sorted_and_include_reserved_mappings() {
    let low = ConnectionId(2);
    let high = ConnectionId(9);
    let mut mappings = NetworkEntityMappings::new();
    mappings
        .reserve(
            high,
            NetworkEntityId::new(1).unwrap(),
            Entity::new(1, 1),
            InboundEntityDomain::Components,
        )
        .unwrap();
    mappings
        .insert(
            low,
            NetworkEntityId::new(2).unwrap(),
            Entity::new(2, 1),
            InboundEntityDomain::Components,
        )
        .unwrap();

    assert_eq!(mappings.peers(), vec![low, high]);
}

#[test]
fn inbound_domains_share_one_physical_entity_in_both_spawn_orders() {
    let peer = ConnectionId(11);
    let network_id = NetworkEntityId::new(17).unwrap();
    let entity = Entity::new(3, 1);
    for (first, second) in [
        (InboundEntityDomain::Components, InboundEntityDomain::EcsIr),
        (InboundEntityDomain::EcsIr, InboundEntityDomain::Components),
    ] {
        let mut mappings = NetworkEntityMappings::new();
        mappings.insert(peer, network_id, entity, first).unwrap();
        mappings.insert(peer, network_id, entity, second).unwrap();

        assert_eq!(mappings.resolve(peer, network_id), Some(entity));
        assert_eq!(
            mappings.inbound_state(peer, network_id, first),
            Some(InboundEntityLeaseState::Active)
        );
        assert_eq!(
            mappings.inbound_state(peer, network_id, second),
            Some(InboundEntityLeaseState::Active)
        );
        assert_eq!(mappings.len(), 1);
        assert_eq!(mappings.peer_len(peer), 1);
        assert!(matches!(
            mappings.insert(peer, network_id, entity, first),
            Err(NetworkEntityError::DuplicateInboundDomain { domain, .. }) if domain == first
        ));
    }
}

#[test]
fn inbound_domains_remove_the_physical_mapping_only_on_the_last_despawn() {
    let peer = ConnectionId(12);
    let network_id = NetworkEntityId::new(18).unwrap();
    let entity = Entity::new(4, 1);
    for (first, second) in [
        (InboundEntityDomain::Components, InboundEntityDomain::EcsIr),
        (InboundEntityDomain::EcsIr, InboundEntityDomain::Components),
    ] {
        let mut mappings = NetworkEntityMappings::new();
        mappings.insert(peer, network_id, entity, first).unwrap();
        mappings.insert(peer, network_id, entity, second).unwrap();

        let first_release = mappings.release_inbound(peer, network_id, first).unwrap();
        assert!(!first_release.physical_removed);
        assert_eq!(mappings.resolve(peer, network_id), Some(entity));
        assert_eq!(
            mappings.inbound_state(peer, network_id, second),
            Some(InboundEntityLeaseState::Active)
        );

        let second_release = mappings.release_inbound(peer, network_id, second).unwrap();
        assert!(second_release.physical_removed);
        assert_eq!(mappings.resolve(peer, network_id), None);
        assert!(mappings.is_empty());
    }
}

#[test]
fn hydrating_a_reservation_activates_only_its_domain() {
    let peer = ConnectionId(13);
    let network_id = NetworkEntityId::new(19).unwrap();
    let entity = Entity::new(5, 1);
    let mut mappings = NetworkEntityMappings::new();
    assert_eq!(
        mappings.hydrate_reserved(peer, network_id, InboundEntityDomain::EcsIr),
        None
    );
    mappings
        .reserve(peer, network_id, entity, InboundEntityDomain::EcsIr)
        .unwrap();
    assert_eq!(
        mappings.inbound_state(peer, network_id, InboundEntityDomain::EcsIr),
        Some(InboundEntityLeaseState::Reserved)
    );
    assert_eq!(mappings.inbound_identity(entity), None);
    assert_eq!(
        mappings.hydrate_reserved(peer, network_id, InboundEntityDomain::Components),
        None
    );

    assert_eq!(
        mappings.hydrate_reserved(peer, network_id, InboundEntityDomain::EcsIr),
        Some(entity)
    );
    assert_eq!(
        mappings.inbound_state(peer, network_id, InboundEntityDomain::EcsIr),
        Some(InboundEntityLeaseState::Active)
    );
    assert_eq!(
        mappings.inbound_state(peer, network_id, InboundEntityDomain::Components),
        None
    );
    assert_eq!(mappings.inbound_identity(entity), Some((peer, network_id)));
    assert_eq!(
        mappings.hydrate_reserved(peer, network_id, InboundEntityDomain::EcsIr),
        None
    );
}

#[test]
fn releasing_a_domain_without_a_lease_changes_nothing() {
    let peer = ConnectionId(14);
    let network_id = NetworkEntityId::new(20).unwrap();
    let entity = Entity::new(6, 1);
    let missing = NetworkEntityError::MissingInboundDomain {
        peer,
        network_id,
        domain: InboundEntityDomain::Components,
    };
    let mut mappings = NetworkEntityMappings::new();
    assert_eq!(
        mappings.release_inbound(peer, network_id, InboundEntityDomain::Components),
        Err(missing.clone())
    );
    mappings
        .reserve(peer, network_id, entity, InboundEntityDomain::EcsIr)
        .unwrap();
    assert_eq!(
        mappings.release_inbound(peer, network_id, InboundEntityDomain::Components),
        Err(missing.clone())
    );
    assert_eq!(
        mappings.inbound_release_removes_physical(peer, network_id, InboundEntityDomain::Components),
        Err(missing)
    );
    assert_eq!(mappings.resolve(peer, network_id), Some(entity));

    assert_eq!(
        mappings.release_inbound(peer, network_id, InboundEntityDomain::EcsIr),
        Ok(InboundEntityRelease {
            entity,
            physical_removed: true,
        })
    );
    assert!(mappings.is_empty());
    assert!(mappings.peers().is_empty());
}

#[test]
fn releasing_the_last_lease_frees_the_entity_for_another_peer() {
    let first = ConnectionId(15);
    let second = ConnectionId(16);
    let network_id = NetworkEntityId::new(21).unwrap();
    let kept_id = NetworkEntityId::new(22).unwrap();
    let entity = Entity::new(7, 1);
    let kept = Entity::new(8, 1);
    let mut mappings = NetworkEntityMappings::new();
    mappings
        .insert(first, network_id, entity, InboundEntityDomain::EcsIr)
        .unwrap();
    mappings
        .insert(first, kept_id, kept, InboundEntityDomain::EcsIr)
        .unwrap();
    assert_eq!(
        mappings.inbound_release_removes_physical(first, network_id, InboundEntityDomain::EcsIr),
        Ok(true)
    );
    mappings
        .release_inbound(first, network_id, InboundEntityDomain::EcsIr)
        .unwrap();
    assert_eq!(mappings.pairs(first), [(kept_id, kept)]);

    mappings
        .insert(second, network_id, entity, InboundEntityDomain::EcsIr)
        .unwrap();
    assert_eq!(mappings.inbound_identity(entity), Some((second, network_id)));
    assert_eq!(mappings.len(), 2);
}

#[test]
fn mapping_limits_reject_the_next_entity_and_keep_the_table() {
    let id = |raw: usize| NetworkEntityId::new(raw as u64 + 1).unwrap();
    let domain = InboundEntityDomain::EcsIr;
    let peers = MAX_NETWORK_ENTITY_MAPPINGS / MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER;
    let mut mappings = NetworkEntityMappings::new();
    let mut next = 0;
    for peer in 0..peers {
        let peer = ConnectionId(peer as u64 + 1);
        for raw in 0..MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER {
            mappings.insert(peer, id(raw), Entity::new(next, 1), domain).unwrap();
            next += 1;
        }
        assert_eq!(
            mappings.insert(
                peer,
                id(MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER),
                Entity::new(next, 1),
                domain
            ),
            Err(NetworkEntityError::PeerMappingLimit)
        );
    }
    let late = ConnectionId(peers as u64 + 1);
    assert_eq!(
        mappings.insert(late, id(0), Entity::new(next, 1), domain),
        Err(NetworkEntityError::GlobalMappingLimit)
    );
    assert_eq!(mappings.check_capacity(late, 0), Ok(()));
    assert_eq!(mappings.len(), MAX_NETWORK_ENTITY_MAPPINGS);
    assert_eq!(mappings.peers().len(), peers);
}

#[test]
fn peer_limit_rejects_only_an_unknown_peer() {
    let id = |raw: u64| NetworkEntityId::new(raw).unwrap();
    let domain = InboundEntityDomain::EcsIr;
    let mut mappings = NetworkEntityMappings::new();
    for peer in 0..MAX_NETWORK_ENTITY_PEERS as u32 {
        mappings
            .insert(ConnectionId(u64::from(peer) + 1), id(1), Entity::new(peer, 1), domain)
            .unwrap();
    }
    let next = Entity::new(MAX_NETWORK_ENTITY_PEERS as u32, 1);
    let unknown = ConnectionId(MAX_NETWORK_ENTITY_PEERS as u64 + 1);
    assert_eq!(
        mappings.insert(unknown, id(1), next, domain),
        Err(NetworkEntityError::PeerLimit)
    );
    mappings.insert(ConnectionId(1), id(2), next, domain).unwrap();
}

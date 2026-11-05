use super::*;
use acacia_core::Entity;

use crate::core::net::ConnectionId;

#[test]
fn allocator_is_monotonic_and_never_returns_zero() {
    let mut allocator = NetworkEntityAllocator::new();
    assert_eq!(allocator.allocate().unwrap().get(), 1);
    assert_eq!(allocator.allocate().unwrap().get(), 2);
    assert_eq!(allocator.next_raw(), Some(3));

    allocator.next = u64::MAX;
    assert!(allocator.can_allocate(1));
    assert_eq!(allocator.allocate().unwrap().get(), u64::MAX);
    assert!(!allocator.can_allocate(1));
    assert_eq!(
        allocator.allocate(),
        Err(NetworkEntityError::IdentitySpaceExhausted)
    );
}

#[test]
fn registry_allocates_new_entities_in_stable_local_order() {
    let mut registry = NetworkEntityRegistry::new();
    let high = Entity::new(10, 1);
    let low = Entity::new(2, 1);
    registry
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [high, low])
        .unwrap();
    assert_eq!(registry.id_for(low).unwrap().get(), 1);
    assert_eq!(registry.id_for(high).unwrap().get(), 2);

    registry
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [high])
        .unwrap();
    let replacement = Entity::new(2, 2);
    registry
        .reconcile_domain(NetworkEntityRegistryDomain::Components, [high, replacement])
        .unwrap();
    assert_eq!(registry.id_for(replacement).unwrap().get(), 3);
    assert_eq!(
        registry.pairs(),
        vec![
            (NetworkEntityId::new(2).unwrap(), high),
            (NetworkEntityId::new(3).unwrap(), replacement),
        ]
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
fn shared_local_registry_replacement_is_rejected_until_mappings_are_cleared() {
    let peer = ConnectionId(9);
    let entity = Entity::new(1, 1);
    let id = NetworkEntityId::new(1).unwrap();
    let first = NetworkEntityRegistry::new();
    let replacement = NetworkEntityRegistry::new();
    let mut mappings = NetworkEntityMappings::new();
    mappings
        .bind_shared_local_registry(first.instance())
        .unwrap();
    mappings
        .insert_shared_local(first.instance(), peer, id, entity)
        .unwrap();

    assert_eq!(
        mappings.bind_shared_local_registry(replacement.instance()),
        Err(NetworkEntityError::RegistryInstanceChanged {
            previous: first.instance(),
            current: replacement.instance(),
        })
    );
    assert_eq!(mappings.clear_shared_local_peer(peer), vec![entity]);
    mappings
        .bind_shared_local_registry(replacement.instance())
        .unwrap();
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
        .reconcile_domain(
            NetworkEntityRegistryDomain::Components,
            [component_only, shared],
        )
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
    assert!(replacement_id.get() > script_id.get());
    assert!(replacement_id.get() > shared_id.get());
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
    assert!(
        registry
            .domain_entities(NetworkEntityRegistryDomain::EcsIr)
            .is_empty()
    );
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
        .insert(
            first_peer,
            first_id,
            entity,
            InboundEntityDomain::Components,
        )
        .unwrap();
    assert_eq!(
        mappings.insert(
            second_peer,
            second_id,
            entity,
            InboundEntityDomain::Components,
        ),
        Err(NetworkEntityError::DuplicateLocalEntity {
            peer: first_peer,
            entity,
        })
    );
    assert_eq!(mappings.len(), 1);
    assert!(mappings.pairs(second_peer).is_empty());
}

#[test]
fn shared_local_insert_maps_two_server_peers_and_peer_clear_is_isolated() {
    let first_peer = ConnectionId(7);
    let second_peer = ConnectionId(8);
    let first_id = NetworkEntityId::new(1).unwrap();
    let second_id = NetworkEntityId::new(2).unwrap();
    let entity = Entity::new(1, 1);
    let mut mappings = NetworkEntityMappings::new();
    mappings
        .insert_shared_local(1, first_peer, first_id, entity)
        .unwrap();
    mappings
        .insert_shared_local(1, second_peer, second_id, entity)
        .unwrap();
    assert_eq!(mappings.len(), 2);
    assert_eq!(mappings.network_id(first_peer, entity), Some(first_id));
    assert_eq!(mappings.network_id(second_peer, entity), Some(second_id));
    assert_eq!(mappings.resolve(first_peer, first_id), Some(entity));
    assert_eq!(mappings.resolve(second_peer, second_id), Some(entity));
    assert_eq!(mappings.clear_shared_local_peer(first_peer), vec![entity]);
    assert_eq!(mappings.resolve(first_peer, first_id), None);
    assert_eq!(mappings.resolve(second_peer, second_id), Some(entity));
    assert_eq!(mappings.len(), 1);
    assert_eq!(
        mappings.remove_shared_local_entity(second_peer, entity),
        Ok(Some(second_id))
    );
    assert!(mappings.is_empty());
    assert!(mappings.owners_by_local.is_empty());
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
            .map(|(network_id, _)| network_id.get())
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

        assert_eq!(mappings.resolve_inbound(peer, network_id), Ok(Some(entity)));
        assert_eq!(
            mappings.inbound_state(peer, network_id, first),
            Ok(Some(InboundEntityLeaseState::Active))
        );
        assert_eq!(
            mappings.inbound_state(peer, network_id, second),
            Ok(Some(InboundEntityLeaseState::Active))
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
        assert_eq!(mappings.resolve_inbound(peer, network_id), Ok(Some(entity)));
        assert_eq!(
            mappings.inbound_state(peer, network_id, second),
            Ok(Some(InboundEntityLeaseState::Active))
        );

        let second_release = mappings.release_inbound(peer, network_id, second).unwrap();
        assert!(second_release.physical_removed);
        assert_eq!(mappings.resolve_inbound(peer, network_id), Ok(None));
        assert!(mappings.is_empty());
    }
}

#[test]
fn rollback_restores_only_its_domain_reservation() {
    let peer = ConnectionId(13);
    let network_id = NetworkEntityId::new(19).unwrap();
    let entity = Entity::new(5, 1);
    let mut mappings = NetworkEntityMappings::new();
    mappings
        .insert(peer, network_id, entity, InboundEntityDomain::Components)
        .unwrap();
    mappings
        .reserve(peer, network_id, entity, InboundEntityDomain::EcsIr)
        .unwrap();
    assert_eq!(
        mappings
            .hydrate_reserved(peer, network_id, InboundEntityDomain::EcsIr)
            .unwrap(),
        Some(entity)
    );
    assert_eq!(
        mappings.restore_reservation(peer, network_id, InboundEntityDomain::EcsIr),
        Ok(true)
    );
    assert_eq!(
        mappings.inbound_state(peer, network_id, InboundEntityDomain::Components),
        Ok(Some(InboundEntityLeaseState::Active))
    );
    assert_eq!(
        mappings.inbound_state(peer, network_id, InboundEntityDomain::EcsIr),
        Ok(Some(InboundEntityLeaseState::Reserved))
    );
    assert_eq!(mappings.len(), 1);
}

#[test]
fn peer_clear_releases_only_the_selected_inbound_domain() {
    let peer = ConnectionId(14);
    let network_id = NetworkEntityId::new(20).unwrap();
    let entity = Entity::new(6, 1);
    let mut mappings = NetworkEntityMappings::new();
    mappings
        .insert(peer, network_id, entity, InboundEntityDomain::Components)
        .unwrap();
    mappings
        .reserve(peer, network_id, entity, InboundEntityDomain::EcsIr)
        .unwrap();

    let releases = mappings
        .clear_inbound_peer(peer, InboundEntityDomain::EcsIr)
        .unwrap();
    assert_eq!(releases.len(), 1);
    assert_eq!(
        releases[0].previous_state,
        InboundEntityLeaseState::Reserved
    );
    assert!(!releases[0].physical_removed);
    assert_eq!(
        mappings.inbound_state(peer, network_id, InboundEntityDomain::Components),
        Ok(Some(InboundEntityLeaseState::Active))
    );
    assert_eq!(
        mappings.inbound_state(peer, network_id, InboundEntityDomain::EcsIr),
        Ok(None)
    );
    assert_eq!(mappings.resolve_inbound(peer, network_id), Ok(Some(entity)));
}

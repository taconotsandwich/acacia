use acacia_core::engine::EntityBits;
use std::collections::HashSet;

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
    registry.reconcile([high, low]).unwrap();
    assert_eq!(registry.id_for(low).unwrap().value(), 1);
    assert_eq!(registry.id_for(high).unwrap().value(), 2);

    registry.reconcile([high]).unwrap();
    let replacement = Entity::new(2, 2);
    registry.reconcile([high, replacement]).unwrap();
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
    first.reconcile([entity]).unwrap();
    replacement.reconcile([entity]).unwrap();

    assert_eq!(first.id_for(entity), replacement.id_for(entity));
    assert_ne!(first.instance(), replacement.instance());
}

#[test]
fn registry_reconcile_is_atomic_when_identity_space_is_exhausted() {
    let mut registry = NetworkEntityRegistry::new();
    let original = Entity::new(1, 1);
    let replacement = Entity::new(2, 1);
    registry.reconcile([original]).unwrap();
    let original_id = registry.id_for(original);
    registry.allocator.next = 0;

    assert_eq!(
        registry.reconcile([replacement]),
        Err(NetworkEntityError::IdentitySpaceExhausted)
    );
    assert_eq!(registry.id_for(original), original_id);
    assert_eq!(registry.id_for(replacement), None);
}

#[test]
fn registry_reconciliation_keeps_staying_identities_and_never_reuses_one() {
    let leaving = Entity::new(1, 1);
    let staying = Entity::new(2, 1);
    let joining = Entity::new(3, 1);
    let mut registry = NetworkEntityRegistry::new();
    registry.reconcile([leaving, staying]).unwrap();
    let leaving_id = registry.id_for(leaving).unwrap();
    let staying_id = registry.id_for(staying).unwrap();

    registry.reconcile([joining, staying]).unwrap();
    let joining_id = registry.id_for(joining).unwrap();
    assert!(joining_id.value() > leaving_id.value());
    assert_eq!(registry.id_for(leaving), None);
    assert_eq!(registry.local_entity(leaving_id), None);
    assert_eq!(registry.id_for(staying), Some(staying_id));
    assert_eq!(registry.local_entity(staying_id), Some(staying));
    assert_eq!(registry.len(), 2);

    registry.reconcile([]).unwrap();
    assert!(registry.is_empty());
    registry.reconcile([staying]).unwrap();
    let returned_id = registry.id_for(staying).unwrap();
    assert!(returned_id.value() > joining_id.value());
    assert_eq!(registry.local_entity(staying_id), None);
}

#[test]
fn registry_reconciliation_is_atomic_at_capacity() {
    let entities = (0..MAX_ACTIVE_NETWORK_ENTITIES)
        .map(|index| Entity::new(index as u32, 1))
        .collect::<Vec<_>>();
    let overflow = Entity::new(MAX_ACTIVE_NETWORK_ENTITIES as u32, 1);
    let mut registry = NetworkEntityRegistry::new();
    registry.reconcile(entities.iter().copied()).unwrap();
    let first_id = registry.id_for(entities[0]);

    assert_eq!(
        registry.reconcile(entities.iter().copied().chain([overflow])),
        Err(NetworkEntityError::ActiveEntityLimit)
    );
    assert_eq!(registry.len(), MAX_ACTIVE_NETWORK_ENTITIES);
    assert_eq!(registry.id_for(entities[0]), first_id);
    assert_eq!(registry.id_for(overflow), None);

    let repeated = entities.iter().chain(&entities).copied();
    registry.reconcile(repeated).unwrap();
    assert_eq!(registry.len(), MAX_ACTIVE_NETWORK_ENTITIES);
}

#[test]
fn an_update_of_the_registry_is_a_reconciliation_that_names_only_the_changes() {
    let entities = [1, 2, 3, 4].map(|index| Entity::new(index, 1));
    let mut registry = NetworkEntityRegistry::new();
    registry.reconcile(entities[..2].iter().copied()).unwrap();
    let state = registry.state();
    let staying = registry.id_for(entities[1]).unwrap();

    registry.update(Vec::new(), &[]).unwrap();
    registry.reconcile(entities[..2].iter().copied()).unwrap();
    assert_eq!(registry.state(), state);

    registry.update(vec![entities[3], entities[2]], &entities[..1]).unwrap();
    assert_ne!(registry.state(), state);
    assert_eq!(
        registry.entities().collect::<HashSet<_>>(),
        entities[1..].iter().copied().collect()
    );
    assert_eq!(registry.id_for(entities[1]), Some(staying));
    let ids = entities[1..]
        .iter()
        .map(|entity| registry.id_for(*entity).unwrap().value());
    assert!(ids.is_sorted());

    let state = registry.state();
    registry.update(Vec::new(), &entities[..2]).unwrap();
    assert_ne!(registry.state(), state);
    assert_eq!(registry.len(), 2);
    assert_eq!(registry.local_entity(staying), None);
    assert_ne!(
        NetworkEntityRegistry::new().state(),
        NetworkEntityRegistry::new().state()
    );
}

#[test]
fn an_update_of_a_full_registry_needs_a_place_for_each_entity_that_joins() {
    let entities = (0..MAX_ACTIVE_NETWORK_ENTITIES as u32 + 2)
        .map(|index| Entity::new(index, 1))
        .collect::<Vec<_>>();
    let (held, joining) = entities.split_at(MAX_ACTIVE_NETWORK_ENTITIES);
    let mut registry = NetworkEntityRegistry::new();
    registry.reconcile(held.iter().copied()).unwrap();
    let state = registry.state();
    assert_eq!(
        registry.update(joining.to_vec(), &held[..1]),
        Err(NetworkEntityError::ActiveEntityLimit)
    );
    assert_eq!(registry.state(), state);
    assert!(registry.id_for(held[0]).is_some());
    registry.update(joining.to_vec(), &held[..2]).unwrap();
    assert_eq!(registry.len(), MAX_ACTIVE_NETWORK_ENTITIES);
}

#[test]
fn mappings_reject_duplicate_network_and_local_identities() {
    let peer = ConnectionId(7);
    let id = NetworkEntityId::new(1).unwrap();
    let other_id = NetworkEntityId::new(2).unwrap();
    let first = Entity::new(1, 1);
    let second = Entity::new(2, 1);
    let taken = NetworkEntityError::DuplicateNetworkIdentity { peer, network_id: id };
    let held = NetworkEntityError::DuplicateLocalEntity { peer, entity: first };
    for state in [InboundEntityLeaseState::Active, InboundEntityLeaseState::Reserved] {
        let mut mappings = NetworkEntityMappings::new();
        match state {
            InboundEntityLeaseState::Active => mappings.insert(peer, id, first).unwrap(),
            InboundEntityLeaseState::Reserved => mappings.reserve(peer, id, first).unwrap(),
        }
        for entity in [first, second] {
            assert_eq!(mappings.insert(peer, id, entity), Err(taken.clone()));
            assert_eq!(mappings.reserve(peer, id, entity), Err(taken.clone()));
        }
        assert_eq!(mappings.insert(peer, other_id, first), Err(held.clone()));
        assert_eq!(mappings.reserve(peer, other_id, first), Err(held.clone()));
        assert_eq!(mappings.pairs(peer), [(id, first)]);
        assert_eq!(mappings.inbound_state(peer, id), Some(state));
    }
}

#[test]
fn normal_insert_rejects_local_entity_owned_by_another_peer() {
    let first_peer = ConnectionId(7);
    let second_peer = ConnectionId(8);
    let first_id = NetworkEntityId::new(1).unwrap();
    let second_id = NetworkEntityId::new(2).unwrap();
    let entity = Entity::new(1, 1);
    let mut mappings = NetworkEntityMappings::new();
    mappings.insert(first_peer, first_id, entity).unwrap();
    assert_eq!(
        mappings.insert(second_peer, second_id, entity),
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
        .insert(peer, NetworkEntityId::new(9).unwrap(), Entity::new(1, 1))
        .unwrap();
    mappings
        .insert(peer, NetworkEntityId::new(2).unwrap(), Entity::new(2, 1))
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
        .reserve(high, NetworkEntityId::new(1).unwrap(), Entity::new(1, 1))
        .unwrap();
    mappings
        .insert(low, NetworkEntityId::new(2).unwrap(), Entity::new(2, 1))
        .unwrap();

    assert_eq!(mappings.peers(), vec![low, high]);
}

#[test]
fn hydrating_a_reservation_activates_it_once() {
    let peer = ConnectionId(13);
    let network_id = NetworkEntityId::new(19).unwrap();
    let other_id = NetworkEntityId::new(20).unwrap();
    let entity = Entity::new(5, 1);
    let mut mappings = NetworkEntityMappings::new();
    assert_eq!(mappings.hydrate_reserved(peer, network_id), None);
    mappings.reserve(peer, network_id, entity).unwrap();
    assert_eq!(
        mappings.inbound_state(peer, network_id),
        Some(InboundEntityLeaseState::Reserved)
    );
    assert_eq!(mappings.resolve(peer, network_id), Some(entity));
    assert_eq!(mappings.inbound_identity(entity), None);
    assert_eq!(mappings.hydrate_reserved(peer, other_id), None);

    assert_eq!(mappings.hydrate_reserved(peer, network_id), Some(entity));
    assert_eq!(
        mappings.inbound_state(peer, network_id),
        Some(InboundEntityLeaseState::Active)
    );
    assert_eq!(mappings.inbound_identity(entity), Some((peer, network_id)));
    assert_eq!(mappings.hydrate_reserved(peer, network_id), None);
}

#[test]
fn releasing_an_unmapped_identity_changes_nothing() {
    let peer = ConnectionId(14);
    let network_id = NetworkEntityId::new(20).unwrap();
    let unmapped_id = NetworkEntityId::new(21).unwrap();
    let entity = Entity::new(6, 1);
    let missing = |network_id| NetworkEntityError::MissingNetworkIdentity { peer, network_id };
    let mut mappings = NetworkEntityMappings::new();
    assert_eq!(mappings.release_inbound(peer, network_id), Err(missing(network_id)));
    mappings.reserve(peer, network_id, entity).unwrap();
    assert_eq!(mappings.release_inbound(peer, unmapped_id), Err(missing(unmapped_id)));
    assert_eq!(mappings.resolve(peer, network_id), Some(entity));

    assert_eq!(mappings.release_inbound(peer, network_id), Ok(entity));
    assert!(mappings.is_empty());
    assert!(mappings.peers().is_empty());
    assert_eq!(mappings.release_inbound(peer, network_id), Err(missing(network_id)));
}

#[test]
fn releasing_a_mapping_frees_the_entity_for_another_peer() {
    let first = ConnectionId(15);
    let second = ConnectionId(16);
    let network_id = NetworkEntityId::new(21).unwrap();
    let kept_id = NetworkEntityId::new(22).unwrap();
    let entity = Entity::new(7, 1);
    let kept = Entity::new(8, 1);
    let mut mappings = NetworkEntityMappings::new();
    mappings.insert(first, network_id, entity).unwrap();
    mappings.insert(first, kept_id, kept).unwrap();
    assert_eq!(mappings.release_inbound(first, network_id), Ok(entity));
    assert_eq!(mappings.pairs(first), [(kept_id, kept)]);

    mappings.insert(second, network_id, entity).unwrap();
    assert_eq!(mappings.inbound_identity(entity), Some((second, network_id)));
    assert_eq!(mappings.len(), 2);
}

#[test]
fn mapping_limits_reject_the_next_entity_and_keep_the_table() {
    let id = |raw: usize| NetworkEntityId::new(raw as u64 + 1).unwrap();
    let peers = MAX_NETWORK_ENTITY_MAPPINGS / MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER;
    let mut mappings = NetworkEntityMappings::new();
    let mut next = 0;
    for peer in 0..peers {
        let peer = ConnectionId(peer as u64 + 1);
        for raw in 0..MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER {
            mappings.insert(peer, id(raw), Entity::new(next, 1)).unwrap();
            next += 1;
        }
        assert_eq!(
            mappings.insert(peer, id(MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER), Entity::new(next, 1)),
            Err(NetworkEntityError::PeerMappingLimit)
        );
    }
    let late = ConnectionId(peers as u64 + 1);
    assert_eq!(
        mappings.insert(late, id(0), Entity::new(next, 1)),
        Err(NetworkEntityError::GlobalMappingLimit)
    );
    assert_eq!(mappings.check_capacity(late, 0), Ok(()));
    assert_eq!(mappings.len(), MAX_NETWORK_ENTITY_MAPPINGS);
    assert_eq!(mappings.peers().len(), peers);
}

#[test]
fn peer_limit_rejects_only_an_unknown_peer() {
    let id = |raw: u64| NetworkEntityId::new(raw).unwrap();
    let mut mappings = NetworkEntityMappings::new();
    for peer in 0..MAX_NETWORK_ENTITY_PEERS as u32 {
        mappings
            .insert(ConnectionId(u64::from(peer) + 1), id(1), Entity::new(peer, 1))
            .unwrap();
    }
    let next = Entity::new(MAX_NETWORK_ENTITY_PEERS as u32, 1);
    let unknown = ConnectionId(MAX_NETWORK_ENTITY_PEERS as u64 + 1);
    assert_eq!(
        mappings.insert(unknown, id(1), next),
        Err(NetworkEntityError::PeerLimit)
    );
    mappings.insert(ConnectionId(1), id(2), next).unwrap();
}

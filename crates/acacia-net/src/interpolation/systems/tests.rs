use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::sync::Arc;

use acacia_ecs::World;

use super::standalone::apply_standalone_structures;
use crate::core::net::ConnectionId;
use crate::interpolation::registry::{InterpolatedTypeRecord, InterpolationRegistry};
use crate::replication::entity::{NetworkEntityId, NetworkEntityMappings};
use crate::replication::wire::{
    ComponentRemoval, DeltaEntry, ReplicatedTypeId, ReplicationMessage,
};
use crate::replication::{InboundEntityDomain, InboundEntityLeaseState};

fn world_with_mappings() -> World {
    let mut world = World::new();
    world.insert_resource(NetworkEntityMappings::new());
    world
}

fn counter_record(
    wire_id: ReplicatedTypeId,
    forgotten: Arc<AtomicUsize>,
) -> InterpolatedTypeRecord {
    InterpolatedTypeRecord {
        wire_id,
        type_name: "Counter",
        ingest_full: Arc::new(|_, _, _, _| Ok(())),
        ingest_current: Arc::new(|_, _, _| Ok(())),
        apply_sample: Arc::new(|_, _, _| 0),
        forget_entity: Arc::new(move |_, _| {
            forgotten.fetch_add(1, AtomicOrdering::Relaxed);
        }),
    }
}

#[test]
fn standalone_duplicate_despawn_is_rejected_before_mutation() {
    let mut world = world_with_mappings();
    let peer = ConnectionId(1);
    let id = NetworkEntityId::new(1).unwrap();
    let entity = world.spawn();
    world
        .resource_mut::<NetworkEntityMappings>()
        .insert(peer, id, entity, InboundEntityDomain::Components)
        .unwrap();
    let message = ReplicationMessage {
        tick: 1,
        spawns: Vec::new(),
        despawns: vec![id, id],
        removals: Vec::new(),
        entries: Vec::new(),
    };

    assert!(apply_standalone_structures(&mut world, peer, &message).is_err());
    assert_eq!(
        world.resource::<NetworkEntityMappings>().resolve(peer, id),
        Some(entity)
    );
    assert!(world.is_alive(entity));
}

#[test]
fn standalone_spawn_hydrates_reserved_local_entity() {
    let mut world = world_with_mappings();
    let peer = ConnectionId(2);
    let id = NetworkEntityId::new(1).unwrap();
    let entity = world.spawn();
    world
        .resource_mut::<NetworkEntityMappings>()
        .reserve(peer, id, entity, InboundEntityDomain::Components)
        .unwrap();
    let message = ReplicationMessage {
        tick: 1,
        spawns: vec![id],
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: vec![DeltaEntry {
            entity: id,
            type_id: 1,
            full: true,
            payload: Vec::new(),
        }],
    };

    apply_standalone_structures(&mut world, peer, &message).unwrap();
    assert_eq!(
        world.resource::<NetworkEntityMappings>().resolve(peer, id),
        Some(entity)
    );
    assert_eq!(
        world.resource::<NetworkEntityMappings>().inbound_state(
            peer,
            id,
            InboundEntityDomain::Components
        ),
        Ok(Some(InboundEntityLeaseState::Active))
    );
}

#[test]
fn standalone_component_removal_forgets_only_the_target_type() {
    let mut world = world_with_mappings();
    let removed = Arc::new(AtomicUsize::new(0));
    let retained = Arc::new(AtomicUsize::new(0));
    let removed_type = ReplicatedTypeId(41);
    let retained_type = ReplicatedTypeId(42);
    let mut registry = InterpolationRegistry::new();
    registry.insert(counter_record(removed_type, removed.clone()));
    registry.insert(counter_record(retained_type, retained.clone()));
    world.insert_resource(registry);

    let peer = ConnectionId(3);
    let id = NetworkEntityId::new(1).unwrap();
    let entity = world.spawn();
    world
        .resource_mut::<NetworkEntityMappings>()
        .insert(peer, id, entity, InboundEntityDomain::Components)
        .unwrap();
    let message = ReplicationMessage {
        tick: 1,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: vec![ComponentRemoval {
            entity: id,
            type_id: removed_type.raw(),
        }],
        entries: Vec::new(),
    };

    apply_standalone_structures(&mut world, peer, &message).unwrap();

    assert_eq!(removed.load(AtomicOrdering::Relaxed), 1);
    assert_eq!(retained.load(AtomicOrdering::Relaxed), 0);
    assert!(world.is_alive(entity));
    assert_eq!(
        world.resource::<NetworkEntityMappings>().resolve(peer, id),
        Some(entity)
    );
}

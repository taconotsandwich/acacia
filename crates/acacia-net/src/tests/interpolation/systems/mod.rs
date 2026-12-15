use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

use acacia_ecs::World;

use super::net_interp_ingest;
use super::standalone::apply_standalone_structures;
use crate::core::channel::ChannelKind;
use crate::core::net::ConnectionId;
use crate::interpolation::buffer::SnapshotBuffer;
use crate::interpolation::config::RenderClock;
use crate::interpolation::registry::{InterpolatedTypeRecord, InterpolationRegistry};
use crate::replication::applied::{AppliedMessage, ReplicationApplied};
use crate::replication::entity::{NetworkEntityId, NetworkEntityMappings};
use crate::replication::wire::{ComponentRemoval, DeltaEntry, ReplicatedTypeId, ReplicationMessage};
use crate::replication::{InboundEntityDomain, InboundEntityLeaseState};

#[derive(Clone, Copy, Debug, PartialEq, acacia_ecs::Component)]
struct FanOutValue(u8);

const FAN_OUT_WIRE_ID: ReplicatedTypeId = ReplicatedTypeId(73);

fn world_with_mappings() -> World {
    let mut world = World::new();
    world.insert_resource(NetworkEntityMappings::new());
    world
}

fn counter_record(wire_id: ReplicatedTypeId, forgotten: Arc<AtomicUsize>) -> InterpolatedTypeRecord {
    InterpolatedTypeRecord {
        wire_id,
        type_name: "Counter",
        ingest_full: Arc::new(|_, _, _, _| Ok(())),
        ingest_current: Arc::new(|_, _, _| Ok(())),
        apply_sample: Arc::new(|_, _, _| 0),
        forget_snapshot: Arc::new(|_, _| {}),
        forget_entity: Arc::new(move |_, _| {
            forgotten.fetch_add(1, AtomicOrdering::Relaxed);
        }),
    }
}

fn fan_out_record() -> InterpolatedTypeRecord {
    InterpolatedTypeRecord {
        wire_id: FAN_OUT_WIRE_ID,
        type_name: "FanOutValue",
        ingest_full: Arc::new(|world, entity, tick, payload| {
            let [value] = payload else {
                return Err(crate::interpolation::InterpolationIngestError::Decode {
                    type_name: "FanOutValue",
                    source: crate::core::codec::ReplicationCodecError::ShortDeltaBuffer {
                        length: payload.len(),
                        mask_bytes: 1,
                    },
                });
            };
            world
                .resource_mut::<SnapshotBuffer<FanOutValue>>()
                .push(entity, tick, FanOutValue(*value));
            Ok(())
        }),
        ingest_current: Arc::new(|world, entity, tick| {
            let value = world.get_component::<FanOutValue>(entity).map(|value| *value).ok_or(
                crate::interpolation::InterpolationIngestError::MissingComponent {
                    type_name: "FanOutValue",
                    entity,
                },
            )?;
            world
                .resource_mut::<SnapshotBuffer<FanOutValue>>()
                .push(entity, tick, value);
            Ok(())
        }),
        apply_sample: Arc::new(|_, _, _| 0),
        forget_snapshot: Arc::new(|world, entity| {
            world.resource_mut::<SnapshotBuffer<FanOutValue>>().remove(entity);
        }),
        forget_entity: Arc::new(|world, entity| {
            world.resource_mut::<SnapshotBuffer<FanOutValue>>().remove(entity);
            world.remove_component::<FanOutValue>(entity);
        }),
    }
}

fn fan_out_world() -> (World, ConnectionId, NetworkEntityId, acacia_core::Entity) {
    let mut world = world_with_mappings();
    world.insert_resource(RenderClock::new());
    world.insert_resource(SnapshotBuffer::<FanOutValue>::new());
    world.insert_resource(ReplicationApplied::new());
    let mut registry = InterpolationRegistry::new();
    registry.insert(fan_out_record());
    world.insert_resource(registry);

    let peer = ConnectionId(4);
    let id = NetworkEntityId::new(1).unwrap();
    let entity = world.spawn();
    world
        .resource_mut::<NetworkEntityMappings>()
        .insert(peer, id, entity, InboundEntityDomain::Components)
        .unwrap();
    (world, peer, id, entity)
}

fn fan_out_message(
    peer: ConnectionId,
    tick: u32,
    removals: Vec<ComponentRemoval>,
    entries: Vec<DeltaEntry>,
) -> AppliedMessage {
    AppliedMessage {
        from: peer,
        channel: ChannelKind::ReliableOrdered,
        message: ReplicationMessage {
            tick,
            spawns: Vec::new(),
            despawns: Vec::new(),
            removals,
            entries,
        },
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
        world
            .resource::<NetworkEntityMappings>()
            .inbound_state(peer, id, InboundEntityDomain::Components),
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
            type_id: removed_type.value(),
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

#[test]
fn fan_out_update_then_removal_leaves_no_snapshot() {
    let (mut world, peer, id, entity) = fan_out_world();
    world.insert(entity, FanOutValue(5));
    world
        .resource_mut::<SnapshotBuffer<FanOutValue>>()
        .push(entity, 5, FanOutValue(5));
    world.remove_component::<FanOutValue>(entity);
    world.resource_mut::<ReplicationApplied>().messages.extend([
        fan_out_message(
            peer,
            10,
            Vec::new(),
            vec![DeltaEntry {
                entity: id,
                type_id: FAN_OUT_WIRE_ID.value(),
                full: true,
                payload: vec![10],
            }],
        ),
        fan_out_message(
            peer,
            11,
            vec![ComponentRemoval {
                entity: id,
                type_id: FAN_OUT_WIRE_ID.value(),
            }],
            Vec::new(),
        ),
    ]);

    net_interp_ingest(&mut world);

    assert!(world.resource::<SnapshotBuffer<FanOutValue>>().newest(entity).is_none());
    assert!(world.get_component::<FanOutValue>(entity).is_none());
}

#[test]
fn fan_out_removal_then_readd_starts_a_fresh_snapshot_lifetime() {
    let (mut world, peer, id, entity) = fan_out_world();
    world
        .resource_mut::<SnapshotBuffer<FanOutValue>>()
        .push(entity, 5, FanOutValue(5));
    world.insert(entity, FanOutValue(11));
    world.resource_mut::<ReplicationApplied>().messages.extend([
        fan_out_message(
            peer,
            10,
            vec![ComponentRemoval {
                entity: id,
                type_id: FAN_OUT_WIRE_ID.value(),
            }],
            Vec::new(),
        ),
        fan_out_message(
            peer,
            11,
            Vec::new(),
            vec![DeltaEntry {
                entity: id,
                type_id: FAN_OUT_WIRE_ID.value(),
                full: true,
                payload: vec![11],
            }],
        ),
    ]);

    net_interp_ingest(&mut world);

    let buffer = world.resource::<SnapshotBuffer<FanOutValue>>();
    assert_eq!(
        buffer.newest(entity),
        Some(&crate::interpolation::buffer::SnapshotEntry {
            tick: 11,
            value: FanOutValue(11),
        })
    );
    assert!(buffer.oldest(entity).is_none());
    assert_eq!(*world.get_component::<FanOutValue>(entity).unwrap(), FanOutValue(11));
}

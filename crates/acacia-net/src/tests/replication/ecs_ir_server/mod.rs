use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::num::NonZeroU64;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_script_fields::field_map::{
    DYNAMIC_TAG_I32, FieldBlobEntry, FieldEntry, FieldMapResource, ReplicationPolicy,
    canonical_network_schema_id, canonical_script_layout_fingerprint,
};
use acacia_scripting_core::script_packet::wire::OwnerKey;
#[cfg(feature = "interest")]
use glam::Vec3;
use {
    acacia_script_fields::{GCHandle, ReferenceId, ScriptReferenceTable},
    acacia_scripting_core::{
        CallbackMask, ManagedScriptEntry, ManagedScriptStore, ScriptFieldMutation,
        ScriptMutationBatch, ScriptSlot, ScriptTypeId, ScriptTypeMap,
    },
};

use super::baseline::*;
use super::chunk::*;
use super::current::*;
use super::errors::EcsIrServerError;
use super::membership::*;
use super::ordering::*;
use super::references::*;
use super::report::*;
use super::server::EcsIrServerReplication;
use super::{MAX_ECS_IR_SERVER_RETAINED_ENTITIES, MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS};
use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
use crate::core::net::ConnectionId;
#[cfg(feature = "interest")]
use crate::interest::{InterestConfig, InterestTracker};
use crate::replication::bridge::{
    MAX_REPLICATION_BRIDGE_BATCHES, MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER,
    ReplicationBridgeError, ReplicationBridgeRole, ReplicationBridgeSession,
};
use crate::replication::ecs_ir_wire::{
    EcsIrMessage, EcsIrScriptKey, EcsIrSnapshotBatch, MAX_SCRIPT_SNAPSHOTS_PER_BATCH,
    decode_ecs_ir_message,
};
use crate::replication::entity::{
    NetworkEntityId, NetworkEntityRegistry, NetworkEntityRegistryDomain,
};
use crate::replication::script::{
    ScriptReplicationCatalog, decode_script_snapshot, discover_script_replication_catalog,
};
use crate::replication::script_reference::{
    MAX_NETWORK_REFERENCE_ID, MAX_NETWORK_REFERENCES_PER_ENTITY,
};

const SCRIPT_TYPE_ID: u64 = 0x5a17_0000_0000_0001;

struct Fixture {
    world: World,
    catalog: ScriptReplicationCatalog,
    entity: Entity,
    entities: Vec<Entity>,
    layout_id: u64,
}

fn field_entry() -> FieldBlobEntry {
    let mut entry = FieldBlobEntry {
        type_id: SCRIPT_TYPE_ID,
        layout_fingerprint: 0,
        network_schema_id: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            type_tag: DYNAMIC_TAG_I32,
            replication: ReplicationPolicy::replicated(false, false),
            ecs_offset: 0,
            name: "Health".to_owned(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    };
    entry.layout_fingerprint = canonical_script_layout_fingerprint(&entry).unwrap();
    entry.network_schema_id = canonical_network_schema_id(&entry).unwrap();
    entry
}

fn fixture() -> Fixture {
    fixture_with_count(1)
}

fn fixture_with_count(count: usize) -> Fixture {
    assert!(count > 0);
    let entry = field_entry();
    let layout_id = entry.layout_fingerprint;
    let field_map = FieldMapResource::from_entries(vec![entry.clone()]);
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        ScriptTypeId(SCRIPT_TYPE_ID),
        "Game.Health".to_owned(),
        layout_id,
        CallbackMask::NONE,
    );
    script_types.register_field_blob(ScriptTypeId(SCRIPT_TYPE_ID), 4, 4, 4);
    let catalog = discover_script_replication_catalog(&field_map, &script_types).unwrap();

    let mut world = World::new();
    world.insert_resource(script_types);
    world.insert_resource(field_map);
    world.insert_resource(ManagedScriptStore::new());
    world.insert_resource(NetworkEntityRegistry::new());
    let mut entities = Vec::with_capacity(count);
    for index in 0..count {
        let entity = world.spawn();
        let entity_bits = entity_bits(entity);
        let slot = ScriptSlot::new(
            GCHandle(u64::try_from(index).unwrap() + 9),
            entity_bits,
            CallbackMask::NONE,
        );
        let health = (i32::try_from(index).unwrap() + 120).to_le_bytes();
        world
            .resource_mut::<ManagedScriptStore>()
            .insert(
                entity,
                ScriptTypeId(SCRIPT_TYPE_ID),
                ManagedScriptEntry::new(slot, health.to_vec()),
                health.len(),
            )
            .unwrap();
        acacia_scripting_core::managed_component::attach(
            &mut world,
            entity,
            ScriptTypeId(SCRIPT_TYPE_ID),
            true,
        );
        entities.push(entity);
    }
    let entity = entities[0];
    Fixture {
        world,
        catalog,
        entity,
        entities,
        layout_id,
    }
}

fn bridge_with(peers: &[ConnectionId]) -> ReplicationBridgeSession {
    let bridge = ReplicationBridgeSession::new();
    bridge.transition(ReplicationBridgeRole::Server, 1).unwrap();
    for peer in peers {
        bridge.connect_peer(*peer).unwrap();
    }
    bridge
}

fn take_message(bridge: &ReplicationBridgeSession) -> (ConnectionId, EcsIrMessage) {
    let length = bridge.next_outbound_len().unwrap().unwrap();
    let mut bytes = vec![0; length];
    let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
    let message = decode_ecs_ir_message(&bytes).unwrap();
    bridge.complete_outbound(lease.id, true).unwrap();
    (lease.peer, message)
}

fn fill_bridge_to_one_free_batch(bridge: &ReplicationBridgeSession, filler_peers: &[ConnectionId]) {
    assert_eq!(bridge.status().outbound_batches, 0);
    let mut remaining = MAX_REPLICATION_BRIDGE_BATCHES - 1;
    for peer in filler_peers {
        let count = remaining.min(MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER);
        for _ in 0..count {
            bridge.enqueue_outbound(*peer, vec![0]).unwrap();
        }
        remaining -= count;
        if remaining == 0 {
            break;
        }
    }
    assert_eq!(remaining, 0);
}

fn drain_snapshot_batches(
    bridge: &ReplicationBridgeSession,
) -> Vec<(ConnectionId, EcsIrSnapshotBatch)> {
    let mut snapshots = Vec::new();
    while let Some(length) = bridge.next_outbound_len().unwrap() {
        let mut bytes = vec![0; length];
        let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
        match decode_ecs_ir_message(&bytes) {
            Ok(EcsIrMessage::Snapshot(batch)) => snapshots.push((lease.peer, batch)),
            Ok(message) => panic!("server emitted an unexpected ECS IR message: {message:?}"),
            Err(_) if bytes == [0] => {}
            Err(error) => panic!("server emitted an invalid ECS IR message: {error}"),
        }
        bridge.complete_outbound(lease.id, true).unwrap();
    }
    snapshots
}

fn snapshot_keys(batch: &EcsIrSnapshotBatch) -> Vec<EcsIrScriptKey> {
    batch
        .scripts()
        .iter()
        .map(|encoded| {
            let snapshot = decode_script_snapshot(encoded).unwrap();
            EcsIrScriptKey::new(snapshot.entity(), snapshot.script_type_id()).unwrap()
        })
        .collect()
}

fn assert_retained_counts(server: &EcsIrServerReplication) {
    assert_eq!(
        server.retained_entities,
        server
            .peers
            .values()
            .map(|baseline| baseline.known_entities.len())
            .sum::<usize>()
    );
    assert_eq!(
        server.retained_script_fingerprints,
        server
            .peers
            .values()
            .map(|baseline| baseline.script_fingerprints.len())
            .sum::<usize>()
    );
}

fn run_saturated_phase(
    fixture: &mut Fixture,
    server: &mut EcsIrServerReplication,
    bridge: &ReplicationBridgeSession,
    peers: &[ConnectionId],
    filler_peers: &[ConnectionId],
    mutations: &ScriptMutationBatch,
    mutate_hot_key: bool,
) -> (
    HashMap<ConnectionId, BTreeMap<EcsIrScriptKey, usize>>,
    Vec<ConnectionId>,
) {
    let mut seen = HashMap::<ConnectionId, BTreeMap<EcsIrScriptKey, usize>>::new();
    let mut progress_order = Vec::new();
    let mut hot_value = 1_000_000i32;
    for _ in 0..128 {
        fill_bridge_to_one_free_batch(bridge, filler_peers);
        let result = server.emit(
            &mut fixture.world,
            &fixture.catalog,
            peers,
            bridge,
            mutations,
        );
        assert_retained_counts(server);
        for (peer, batch) in drain_snapshot_batches(bridge) {
            let keys = snapshot_keys(&batch);
            assert!(keys.windows(2).all(|pair| pair[0] < pair[1]));
            if !keys.is_empty() {
                progress_order.push(peer);
            }
            let peer_seen = seen.entry(peer).or_default();
            for key in keys {
                *peer_seen.entry(key).or_default() += 1;
            }
        }
        match result {
            Ok(report) if report.journal_covered() => {
                return (seen, progress_order);
            }
            Ok(report) => {
                assert!(
                    report.global_backpressure().is_some() || !report.blocked_peers().is_empty()
                );
                let every_peer_reached_suffix = peers.iter().all(|peer| {
                    seen.get(peer)
                        .is_some_and(|keys| keys.len() == fixture.entities.len())
                });
                if mutate_hot_key && !every_peer_reached_suffix {
                    let entity = fixture.entities[0];
                    set_entity_health(fixture, entity, hot_value);
                    hot_value += 1;
                }
            }
            Err(error) => panic!("unexpected saturated emission error: {error}"),
        }
    }
    let reference_fingerprints = &server.peers[&peers[0]].script_fingerprints;
    let diagnostics = peers
        .iter()
        .map(|peer| {
            let baseline = &server.peers[peer];
            (
                *peer,
                seen.get(peer).map_or(0, BTreeMap::len),
                seen.get(peer)
                    .map_or(0, |keys| keys.values().copied().sum::<usize>()),
                baseline.script_fingerprints.len(),
                baseline
                    .script_fingerprints
                    .iter()
                    .filter(|(key, fingerprint)| {
                        reference_fingerprints.get(key) != Some(fingerprint)
                    })
                    .count(),
                baseline.initialized,
                baseline.script_scan_cursor,
            )
        })
        .collect::<Vec<_>>();
    panic!(
        "saturated ECS IR emission did not converge (mutate_hot_key={mutate_hot_key}, diagnostics={diagnostics:?})"
    );
}

fn entity_bits(entity: Entity) -> u64 {
    (entity.generation() as u64) << 32 | entity.index() as u64
}

fn script_owner(fixture: &Fixture, entity: Entity) -> OwnerKey {
    let attachment_identity = fixture
        .world
        .resource::<ManagedScriptStore>()
        .get(entity, ScriptTypeId(SCRIPT_TYPE_ID))
        .unwrap()
        .attachment_identity();
    OwnerKey::script(
        entity_bits(entity),
        SCRIPT_TYPE_ID,
        fixture.layout_id,
        attachment_identity,
    )
    .unwrap()
}

fn set_health(fixture: &mut Fixture, health: i32) {
    let entity = fixture.entity;
    set_entity_health(fixture, entity, health);
}

fn set_entity_health(fixture: &mut Fixture, entity: Entity, health: i32) {
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .fixed_fields_mut(entity, ScriptTypeId(SCRIPT_TYPE_ID))
        .unwrap()
        .copy_from_slice(&health.to_le_bytes());
}

mod dependencies;
mod runtime;
mod snapshots;

mod nodes;

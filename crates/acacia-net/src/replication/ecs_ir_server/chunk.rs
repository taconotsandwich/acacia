use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
use crate::core::net::ConnectionId;

use super::super::EcsIrEntityOwner;
use super::super::bridge::ReplicationBridgeSession;
use super::super::ecs_ir_wire::{EcsIrInputAck, EcsIrSnapshotTime};
use super::super::ecs_ir_wire::{
    EcsIrMessage, EcsIrScriptKey, EcsIrSnapshotBatch, MAX_SCRIPT_SNAPSHOTS_PER_BATCH,
    MAX_STRUCTURAL_ENTITIES_PER_MESSAGE, encode_ecs_ir_message,
};
use super::super::entity::NetworkEntityId;
use super::baseline::{PeerBaseline, ScriptSnapshotFingerprint};
use super::errors::EcsIrServerError;
use super::report::PeerEmission;

/// The most bytes the varint length of a script takes: a byte holds seven
/// bits, and no script outgrows an application payload.
const MAX_SCRIPT_LENGTH_BYTES: usize = 4;
const _: () = assert!(MAX_APPLICATION_PAYLOAD_BYTES < 1 << (7 * MAX_SCRIPT_LENGTH_BYTES));

pub(super) enum Change {
    Spawn(InitialSpawn),
    Owner(EcsIrEntityOwner),
    Despawn(NetworkEntityId),
    Remove(EcsIrScriptKey),
    Script(
        EcsIrScriptKey,
        ScriptSnapshotFingerprint,
        Vec<u8>,
        Option<EcsIrInputAck>,
    ),
}

pub(super) struct InitialSpawn {
    pub(super) nodes: Vec<(EcsIrEntityOwner, Option<super::super::ecs_ir_wire::EcsIrNode>)>,
    pub(super) scripts: Vec<(EcsIrScriptKey, ScriptSnapshotFingerprint, Vec<u8>)>,
    pub(super) input_acks: Vec<EcsIrInputAck>,
}

impl InitialSpawn {
    fn encoded_len(&self) -> usize {
        self.nodes
            .iter()
            .map(|(_, node)| 24 + node.as_ref().map_or(0, |node| node.encoded_len()))
            .sum::<usize>()
            + self
                .scripts
                .iter()
                .map(|(_, _, bytes)| MAX_SCRIPT_LENGTH_BYTES + bytes.len())
                .sum::<usize>()
            + self.input_acks.len() * EcsIrInputAck::ENCODED_LEN
    }
}

pub(super) fn push_change(
    change: Change,
    peer: ConnectionId,
    baseline: &mut PeerBaseline,
    pending: &mut PendingChunk,
    bridge: &ReplicationBridgeSession,
    report: &mut PeerEmission,
    catalog: &super::super::script::ScriptReplicationCatalog,
) -> Result<(), EcsIrServerError> {
    if !pending.can_push(&change) {
        flush_chunk(peer, baseline, pending, bridge, report, catalog)?;
    }
    if !pending.can_push(&change) {
        return Err(EcsIrServerError::ChangeExceedsChunkLimit);
    }
    pending.push(change);
    Ok(())
}

pub(super) fn flush_chunk(
    peer: ConnectionId,
    baseline: &mut PeerBaseline,
    pending: &mut PendingChunk,
    bridge: &ReplicationBridgeSession,
    report: &mut PeerEmission,
    catalog: &super::super::script::ScriptReplicationCatalog,
) -> Result<(), EcsIrServerError> {
    if pending.is_empty() {
        return Ok(());
    }
    let (sequence, next_sequence) = baseline.sequence()?;
    let PendingChunk {
        mut spawns,
        despawns,
        mut removals,
        script_fingerprints,
        scripts,
        mut owners,
        mut nodes,
        mut input_acks,
        scan_cursor_after,
        encoded_bytes: _,
        time,
    } = std::mem::replace(pending, PendingChunk::new(pending.time));
    spawns.sort_unstable();
    nodes.sort_unstable_by_key(|node| node.entity);
    input_acks.sort_unstable_by_key(|ack| ack.key());
    removals.sort_unstable();
    owners.sort_unstable_by_key(|owner| owner.entity());
    let mut script_entries = script_fingerprints
        .into_iter()
        .zip(scripts)
        .map(|((key, fingerprint), bytes)| (key, fingerprint, bytes))
        .collect::<Vec<_>>();
    script_entries.sort_unstable_by_key(|(key, _, _)| *key);
    let mut script_fingerprints = Vec::with_capacity(script_entries.len());
    let mut scripts = Vec::with_capacity(script_entries.len());
    for (key, fingerprint, bytes) in script_entries {
        script_fingerprints.push((key, fingerprint));
        scripts.push(bytes);
    }
    let script_keys = script_fingerprints.iter().map(|(key, _)| *key).collect::<Vec<_>>();
    let batch = EcsIrSnapshotBatch::new(sequence, time, spawns, despawns, removals, scripts)?
        .with_owners(owners)?
        .with_nodes(nodes)?
        .with_input_acks(input_acks)?;
    baseline.preflight_retained(&batch, &script_keys)?;
    let message = EcsIrMessage::Snapshot(catalog.encode_network_batch(&batch)?);
    let payload = encode_ecs_ir_message(&message)?;
    let payload_len = payload.len();
    bridge
        .enqueue_outbound(peer, payload)
        .map_err(|source| EcsIrServerError::PeerBridge { peer, source })?;
    baseline.apply_retained(&batch, &script_fingerprints, scan_cursor_after, next_sequence);
    report.chunks = report.chunks.checked_add(1).ok_or(EcsIrServerError::CounterOverflow)?;
    report.bytes = report
        .bytes
        .checked_add(payload_len)
        .ok_or(EcsIrServerError::CounterOverflow)?;
    Ok(())
}

pub(super) struct PendingChunk {
    time: EcsIrSnapshotTime,
    pub(super) spawns: Vec<NetworkEntityId>,
    pub(super) despawns: Vec<NetworkEntityId>,
    pub(super) removals: Vec<EcsIrScriptKey>,
    pub(super) script_fingerprints: Vec<(EcsIrScriptKey, ScriptSnapshotFingerprint)>,
    pub(super) scripts: Vec<Vec<u8>>,
    pub(super) owners: Vec<EcsIrEntityOwner>,
    pub(super) nodes: Vec<super::super::ecs_ir_wire::EcsIrNode>,
    pub(super) input_acks: Vec<EcsIrInputAck>,
    pub(super) scan_cursor_after: Option<EcsIrScriptKey>,
    pub(super) encoded_bytes: usize,
}

impl PendingChunk {
    pub(super) fn new(time: EcsIrSnapshotTime) -> Self {
        Self {
            time,
            spawns: Vec::new(),
            despawns: Vec::new(),
            removals: Vec::new(),
            script_fingerprints: Vec::new(),
            scripts: Vec::new(),
            owners: Vec::new(),
            nodes: Vec::new(),
            input_acks: Vec::new(),
            scan_cursor_after: None,
            encoded_bytes: 60,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.spawns.is_empty()
            && self.despawns.is_empty()
            && self.removals.is_empty()
            && self.scripts.is_empty()
            && self.owners.is_empty()
    }

    pub(super) fn can_push(&self, change: &Change) -> bool {
        let structural = self.spawns.len() + self.despawns.len();
        let scripts = self.removals.len() + self.scripts.len();
        let additional = match change {
            Change::Spawn(group) => {
                if structural + group.nodes.len() > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE
                    || self.owners.len() + group.nodes.len() > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE
                    || scripts + group.scripts.len() > MAX_SCRIPT_SNAPSHOTS_PER_BATCH
                {
                    return false;
                }
                group.encoded_len()
            }
            Change::Owner(_) => {
                if self.owners.len() >= MAX_STRUCTURAL_ENTITIES_PER_MESSAGE {
                    return false;
                }
                16
            }
            Change::Despawn(_) => {
                if structural >= MAX_STRUCTURAL_ENTITIES_PER_MESSAGE {
                    return false;
                }
                8
            }
            Change::Remove(_) => {
                if scripts >= MAX_SCRIPT_SNAPSHOTS_PER_BATCH {
                    return false;
                }
                16
            }
            Change::Script(_, _, bytes, ack) => {
                if scripts >= MAX_SCRIPT_SNAPSHOTS_PER_BATCH {
                    return false;
                }
                let Some(additional) = MAX_SCRIPT_LENGTH_BYTES.checked_add(bytes.len()) else {
                    return false;
                };
                additional + ack.map_or(0, |_| EcsIrInputAck::ENCODED_LEN)
            }
        };
        self.encoded_bytes
            .checked_add(additional)
            .is_some_and(|total| total <= MAX_APPLICATION_PAYLOAD_BYTES)
    }

    pub(super) fn push(&mut self, change: Change) {
        match change {
            Change::Spawn(group) => {
                self.encoded_bytes += group.encoded_len();
                self.input_acks.extend(group.input_acks);
                for (owner, node) in group.nodes {
                    self.spawns.push(owner.entity());
                    self.owners.push(owner);
                    if let Some(node) = node {
                        self.nodes.push(node);
                    }
                }
                for (key, fingerprint, bytes) in group.scripts {
                    self.script_fingerprints.push((key, fingerprint));
                    self.scripts.push(bytes);
                }
            }
            Change::Owner(owner) => {
                self.owners.push(owner);
                self.encoded_bytes += 16;
            }
            Change::Despawn(entity) => {
                self.despawns.push(entity);
                self.encoded_bytes += 8;
            }
            Change::Remove(key) => {
                self.removals.push(key);
                self.encoded_bytes += 16;
            }
            Change::Script(key, fingerprint, bytes, ack) => {
                if let Some(ack) = ack {
                    self.input_acks.push(ack);
                    self.encoded_bytes += EcsIrInputAck::ENCODED_LEN;
                }
                self.encoded_bytes += MAX_SCRIPT_LENGTH_BYTES + bytes.len();
                self.script_fingerprints.push((key, fingerprint));
                self.scripts.push(bytes);
            }
        }
    }
}

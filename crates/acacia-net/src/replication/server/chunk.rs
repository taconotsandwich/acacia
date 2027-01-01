use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
use crate::core::net::ConnectionId;

use super::super::NetworkEntityOwner;
use super::super::bridge::ReplicationBridgeSession;
use super::super::entity::NetworkEntityId;
use super::super::wire::{InputAck, SnapshotTime};
use super::super::wire::{
    MAX_SCRIPT_SNAPSHOTS_PER_BATCH, MAX_STRUCTURAL_ENTITIES_PER_MESSAGE, NetworkScriptKey, ReplicationMessage,
    SnapshotBatch, encode_replication_message,
};
use super::baseline::PeerBaseline;
use super::errors::ServerReplicationError;
use super::report::PeerEmission;
use super::snapshots::SentScript;

/// The most bytes the varint length of a script takes: a byte holds seven
/// bits, and no script outgrows an application payload.
const MAX_SCRIPT_LENGTH_BYTES: usize = 4;
const _: () = assert!(MAX_APPLICATION_PAYLOAD_BYTES < 1 << (7 * MAX_SCRIPT_LENGTH_BYTES));

pub(super) enum Change {
    Spawn(InitialSpawn),
    Owner(NetworkEntityOwner),
    Despawn(NetworkEntityId),
    Remove(NetworkScriptKey),
    Script(NetworkScriptKey, SentScript, Vec<u8>, Option<InputAck>),
}

pub(super) struct InitialSpawn {
    pub(super) nodes: Vec<(NetworkEntityOwner, Option<super::super::wire::ReplicatedNode>)>,
    pub(super) scripts: Vec<(NetworkScriptKey, SentScript, Vec<u8>)>,
    pub(super) input_acks: Vec<InputAck>,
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
            + self.input_acks.len() * InputAck::ENCODED_LEN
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
) -> Result<(), ServerReplicationError> {
    if !pending.can_push(&change) {
        flush_chunk(peer, baseline, pending, bridge, report, catalog)?;
    }
    if !pending.can_push(&change) {
        return Err(ServerReplicationError::ChangeExceedsChunkLimit);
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
) -> Result<(), ServerReplicationError> {
    if pending.is_empty() {
        return Ok(());
    }
    let (sequence, next_sequence) = baseline.sequence()?;
    let PendingChunk {
        mut spawns,
        despawns,
        mut removals,
        sent_scripts,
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
    let mut script_entries = sent_scripts
        .into_iter()
        .zip(scripts)
        .map(|((key, sent), bytes)| (key, sent, bytes))
        .collect::<Vec<_>>();
    script_entries.sort_unstable_by_key(|(key, _, _)| *key);
    let mut sent_scripts = Vec::with_capacity(script_entries.len());
    let mut scripts = Vec::with_capacity(script_entries.len());
    for (key, sent, bytes) in script_entries {
        sent_scripts.push((key, sent));
        scripts.push(bytes);
    }
    let script_keys = sent_scripts.iter().map(|(key, _)| *key).collect::<Vec<_>>();
    let mut batch = SnapshotBatch::new(sequence, time, spawns, despawns, removals, scripts)?
        .with_owners(owners)?
        .with_nodes(nodes)?
        .with_input_acks(input_acks)?;
    baseline.preflight_retained(&batch, &script_keys)?;
    let message = ReplicationMessage::Snapshot(catalog.take_network_batch(&mut batch)?);
    let payload = encode_replication_message(&message)?;
    let payload_len = payload.len();
    bridge
        .enqueue_outbound(peer, payload)
        .map_err(|source| ServerReplicationError::PeerBridge { peer, source })?;
    baseline.apply_retained(&batch, &sent_scripts, scan_cursor_after, next_sequence);
    report.chunks = report
        .chunks
        .checked_add(1)
        .ok_or(ServerReplicationError::CounterOverflow)?;
    report.bytes = report
        .bytes
        .checked_add(payload_len)
        .ok_or(ServerReplicationError::CounterOverflow)?;
    Ok(())
}

pub(super) struct PendingChunk {
    time: SnapshotTime,
    pub(super) spawns: Vec<NetworkEntityId>,
    pub(super) despawns: Vec<NetworkEntityId>,
    pub(super) removals: Vec<NetworkScriptKey>,
    pub(super) sent_scripts: Vec<(NetworkScriptKey, SentScript)>,
    pub(super) scripts: Vec<Vec<u8>>,
    pub(super) owners: Vec<NetworkEntityOwner>,
    pub(super) nodes: Vec<super::super::wire::ReplicatedNode>,
    pub(super) input_acks: Vec<InputAck>,
    pub(super) scan_cursor_after: Option<NetworkScriptKey>,
    pub(super) encoded_bytes: usize,
}

impl PendingChunk {
    pub(super) fn new(time: SnapshotTime) -> Self {
        Self {
            time,
            spawns: Vec::new(),
            despawns: Vec::new(),
            removals: Vec::new(),
            sent_scripts: Vec::new(),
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
                additional + ack.map_or(0, |_| InputAck::ENCODED_LEN)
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
                for (key, sent, bytes) in group.scripts {
                    self.sent_scripts.push((key, sent));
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
            Change::Script(key, sent, bytes, ack) => {
                if let Some(ack) = ack {
                    self.input_acks.push(ack);
                    self.encoded_bytes += InputAck::ENCODED_LEN;
                }
                self.encoded_bytes += MAX_SCRIPT_LENGTH_BYTES + bytes.len();
                self.sent_scripts.push((key, sent));
                self.scripts.push(bytes);
            }
        }
    }
}

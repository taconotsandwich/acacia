use std::collections::HashSet;
use std::num::NonZeroU64;
use std::ops::RangeInclusive;

use acacia_binary::{BinaryError, binary_io::ByteReader};

use super::ownership::NetworkEntityOwner;
use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
use crate::core::net_serializable::NetReader;
use crate::replication::entity::NetworkEntityId;
use crate::replication::schema::{ScriptSchemaAccept, ScriptSchemaOffer};

mod snapshot;
use snapshot::{decode_snapshot, encode_snapshot};
mod input;
pub use input::InputAck;
mod clock;
pub use clock::{ClockSample, SnapshotTime};
mod node;
pub use node::{ReplicatedNode, ReplicatedNodeSource};

pub const MAX_SCRIPT_SNAPSHOTS_PER_BATCH: usize = 16_384;
pub const MAX_STRUCTURAL_ENTITIES_PER_MESSAGE: usize = 65_536;

const MAGIC: [u8; 4] = *b"ACIR";
const REPLICATION_WIRE_VERSION: u8 = 0;
const HEADER_BYTES: usize = 8;
/// A script takes a length and at least one byte.
const MIN_SCRIPT_BYTES: usize = 2;
const KIND_SCHEMA_OFFER: u8 = 1;
const KIND_SCHEMA_ACCEPT: u8 = 2;
const KIND_SNAPSHOT: u8 = 3;
const KIND_ACK: u8 = 4;
const KIND_INITIAL_COMPLETE: u8 = 5;
const KIND_INITIAL_READY: u8 = 6;
const KIND_RPC: u8 = 7;
const KIND_CLOCK_PROBE: u8 = 8;
const KIND_CLOCK_SAMPLE: u8 = 9;

#[derive(Clone, Debug, PartialEq)]
pub enum ReplicationMessage {
    SchemaOffer(ScriptSchemaOffer),
    SchemaAccept(ScriptSchemaAccept),
    Snapshot(SnapshotBatch),
    Ack(ReplicationAck),
    InitialStateComplete(Option<NonZeroU64>),
    InitialStateReady(Option<NonZeroU64>),
    Rpc(crate::rpc::ScriptRpcCall),
    ClockProbe(NonZeroU64),
    ClockSample(ClockSample),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplicationAck {
    sequence: NonZeroU64,
}

impl ReplicationAck {
    pub const fn new(sequence: NonZeroU64) -> Self {
        Self { sequence }
    }

    pub const fn sequence(self) -> NonZeroU64 {
        self.sequence
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotBatch {
    sequence: NonZeroU64,
    time: SnapshotTime,
    spawns: Vec<NetworkEntityId>,
    despawns: Vec<NetworkEntityId>,
    removed_scripts: Vec<NetworkScriptKey>,
    scripts: Vec<Vec<u8>>,
    owners: Vec<NetworkEntityOwner>,
    nodes: Vec<ReplicatedNode>,
    input_acks: Vec<InputAck>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct NetworkScriptKey {
    entity: NetworkEntityId,
    script_type_id: NonZeroU64,
}

impl NetworkScriptKey {
    pub fn new(entity: NetworkEntityId, script_type_id: u64) -> Result<Self, ReplicationWireError> {
        let script_type_id = NonZeroU64::new(script_type_id).ok_or(ReplicationWireError::ZeroScriptTypeIdentity)?;
        Ok(Self { entity, script_type_id })
    }

    pub const fn entity(self) -> NetworkEntityId {
        self.entity
    }

    pub const fn script_type_id(self) -> u64 {
        self.script_type_id.get()
    }

    /// The keys of every script that `entity` can have.
    pub(crate) const fn all_of(entity: NetworkEntityId) -> RangeInclusive<Self> {
        let first = Self {
            entity,
            script_type_id: NonZeroU64::MIN,
        };
        let last = Self {
            entity,
            script_type_id: NonZeroU64::MAX,
        };
        first..=last
    }
}

impl SnapshotBatch {
    pub fn new(
        sequence: NonZeroU64,
        time: SnapshotTime,
        spawns: Vec<NetworkEntityId>,
        despawns: Vec<NetworkEntityId>,
        removed_scripts: Vec<NetworkScriptKey>,
        scripts: Vec<Vec<u8>>,
    ) -> Result<Self, ReplicationWireError> {
        validate_structural_ids(&spawns, "spawn")?;
        validate_structural_ids(&despawns, "despawn")?;
        if spawns.len().saturating_add(despawns.len()) > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE {
            return Err(ReplicationWireError::StructuralLimit);
        }
        let spawned = spawns.iter().copied().collect::<HashSet<_>>();
        if despawns.iter().any(|id| spawned.contains(id)) {
            return Err(ReplicationWireError::ConflictingStructuralIdentity);
        }
        validate_script_removals(&removed_scripts)?;
        let despawned = despawns.iter().copied().collect::<HashSet<_>>();
        if removed_scripts
            .iter()
            .any(|key| despawned.contains(&key.entity) || spawned.contains(&key.entity))
        {
            return Err(ReplicationWireError::RedundantScriptRemoval);
        }
        if removed_scripts.len().saturating_add(scripts.len()) > MAX_SCRIPT_SNAPSHOTS_PER_BATCH {
            return Err(ReplicationWireError::ScriptLimit);
        }
        if scripts.iter().any(Vec::is_empty) {
            return Err(ReplicationWireError::EmptyScriptSnapshot);
        }
        Ok(Self {
            sequence,
            time,
            spawns,
            despawns,
            removed_scripts,
            scripts,
            owners: Vec::new(),
            nodes: Vec::new(),
            input_acks: Vec::new(),
        })
    }

    pub fn with_owners(mut self, owners: Vec<NetworkEntityOwner>) -> Result<Self, ReplicationWireError> {
        if owners.len() > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE {
            return Err(ReplicationWireError::StructuralLimit);
        }
        for (index, owner) in owners.iter().enumerate() {
            if index > 0 && owners[index - 1].entity() >= owner.entity() {
                return Err(ReplicationWireError::UnsortedStructuralIdentity { kind: "owner", index });
            }
            if self.despawns.binary_search(&owner.entity()).is_ok() {
                return Err(ReplicationWireError::OwnerForDespawn);
            }
        }
        self.owners = owners;
        Ok(self)
    }

    pub fn with_input_acks(mut self, acks: Vec<InputAck>) -> Result<Self, ReplicationWireError> {
        input::validate(&self, &acks)?;
        self.input_acks = acks;
        Ok(self)
    }

    pub fn input_acks(&self) -> &[InputAck] {
        &self.input_acks
    }

    pub fn owners(&self) -> &[NetworkEntityOwner] {
        &self.owners
    }

    pub fn with_nodes(mut self, nodes: Vec<ReplicatedNode>) -> Result<Self, ReplicationWireError> {
        if nodes.len() > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE {
            return Err(ReplicationWireError::StructuralLimit);
        }
        for (index, node) in nodes.iter().enumerate() {
            if index > 0 && nodes[index - 1].entity >= node.entity {
                return Err(ReplicationWireError::UnsortedStructuralIdentity { kind: "node", index });
            }
            if self.spawns.binary_search(&node.entity).is_err() {
                return Err(ReplicationWireError::NodeWithoutSpawn);
            }
        }
        node::validate_nodes(&nodes, &self.despawns)?;
        self.nodes = nodes;
        Ok(self)
    }

    pub fn nodes(&self) -> &[ReplicatedNode] {
        &self.nodes
    }

    pub const fn sequence(&self) -> NonZeroU64 {
        self.sequence
    }

    pub const fn time(&self) -> SnapshotTime {
        self.time
    }

    pub fn spawns(&self) -> &[NetworkEntityId] {
        &self.spawns
    }

    pub fn despawns(&self) -> &[NetworkEntityId] {
        &self.despawns
    }

    pub fn removed_scripts(&self) -> &[NetworkScriptKey] {
        &self.removed_scripts
    }

    pub fn scripts(&self) -> &[Vec<u8>] {
        &self.scripts
    }

    /// Takes the scripts out of the batch, which keeps the rest.
    pub(crate) fn take_scripts(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.scripts)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ReplicationWireError {
    #[error("replication input acknowledgment requires a matching script snapshot and nonzero owner")]
    InvalidInputAck,
    #[error("replication clock nonce and step must be nonzero")]
    InvalidClock,
    #[error("replication node source must identify a complete asset instance in the same batch")]
    InvalidNodeSource,
    #[error("replication node pose is invalid or disagrees with its dimension")]
    InvalidNodePose,
    #[error("replication node parent is invalid")]
    InvalidNodeParent,
    #[error("replication payload exceeds the transport limit")]
    PayloadLimit,
    #[error("replication payload has an invalid header")]
    InvalidHeader,
    #[error("replication payload: unsupported version {0}; expected {REPLICATION_WIRE_VERSION}")]
    UnsupportedVersion(u8),
    #[error("replication payload uses unknown message kind {0}")]
    UnknownKind(u8),
    #[error("replication payload is truncated")]
    Truncated,
    #[error("replication payload has trailing bytes")]
    TrailingBytes,
    #[error("replication schema payload is invalid: {0}")]
    InvalidSchema(String),
    #[error("replication snapshot sequence must be nonzero")]
    ZeroSequence,
    #[error("replication structural entity limit exceeded")]
    StructuralLimit,
    #[error("replication script snapshot limit exceeded")]
    ScriptLimit,
    #[error("replication {kind} identities are not strictly sorted at index {index}")]
    UnsortedStructuralIdentity { kind: &'static str, index: usize },
    #[error("replication snapshot both spawns and despawns one identity")]
    ConflictingStructuralIdentity,
    #[error("replication script type identity must be nonzero")]
    ZeroScriptTypeIdentity,
    #[error("replication owner identity must be nonzero; use None for server ownership")]
    ZeroOwnerIdentity,
    #[error("replication ownership update targets a despawned entity")]
    OwnerForDespawn,
    #[error("replication node metadata requires a spawn in the same batch")]
    NodeWithoutSpawn,
    #[error("replication node has an invalid dimension")]
    InvalidNodeDimension,
    #[error("replication script removals are not strictly sorted at index {index}")]
    UnsortedScriptRemoval { index: usize },
    #[error("replication script removal conflicts with an entity structural change")]
    RedundantScriptRemoval,
    #[error("replication script snapshot is empty")]
    EmptyScriptSnapshot,
    #[error("replication encoded length overflows its wire field")]
    LengthOverflow,
    #[error("replication entity RPC is invalid: {0}")]
    InvalidRpc(String),
}

pub fn encode_replication_message(message: &ReplicationMessage) -> Result<Vec<u8>, ReplicationWireError> {
    let mut output = Vec::with_capacity(HEADER_BYTES + 64);
    output.extend_from_slice(&MAGIC);
    output.push(REPLICATION_WIRE_VERSION);
    output.push(match message {
        ReplicationMessage::SchemaOffer(_) => KIND_SCHEMA_OFFER,
        ReplicationMessage::SchemaAccept(_) => KIND_SCHEMA_ACCEPT,
        ReplicationMessage::Snapshot(_) => KIND_SNAPSHOT,
        ReplicationMessage::Ack(_) => KIND_ACK,
        ReplicationMessage::InitialStateComplete(_) => KIND_INITIAL_COMPLETE,
        ReplicationMessage::InitialStateReady(_) => KIND_INITIAL_READY,
        ReplicationMessage::Rpc(_) => KIND_RPC,
        ReplicationMessage::ClockProbe(_) => KIND_CLOCK_PROBE,
        ReplicationMessage::ClockSample(_) => KIND_CLOCK_SAMPLE,
    });
    output.extend_from_slice(&0_u16.to_le_bytes());

    match message {
        ReplicationMessage::SchemaOffer(offer) => encode_schema(&mut output, offer)?,
        ReplicationMessage::SchemaAccept(accept) => encode_schema(&mut output, accept)?,
        ReplicationMessage::Snapshot(batch) => encode_snapshot(&mut output, batch)?,
        ReplicationMessage::Ack(ack) => output.extend_from_slice(&ack.sequence.get().to_le_bytes()),
        ReplicationMessage::Rpc(call) => checked_extend(&mut output, &call.encode())?,
        ReplicationMessage::ClockProbe(nonce) => output.extend_from_slice(&nonce.get().to_le_bytes()),
        ReplicationMessage::ClockSample(sample) => sample.encode(&mut output),
        ReplicationMessage::InitialStateComplete(sequence) | ReplicationMessage::InitialStateReady(sequence) => {
            output.extend_from_slice(&sequence.map_or(0, NonZeroU64::get).to_le_bytes())
        }
    }
    if output.len() > MAX_APPLICATION_PAYLOAD_BYTES {
        return Err(ReplicationWireError::PayloadLimit);
    }
    Ok(output)
}

pub fn decode_replication_message(bytes: &[u8]) -> Result<ReplicationMessage, ReplicationWireError> {
    if bytes.len() > MAX_APPLICATION_PAYLOAD_BYTES {
        return Err(ReplicationWireError::PayloadLimit);
    }
    let header = bytes.get(..HEADER_BYTES).ok_or(ReplicationWireError::Truncated)?;
    if header[..4] != MAGIC || header[6..8] != [0, 0] {
        return Err(ReplicationWireError::InvalidHeader);
    }
    if header[4] != REPLICATION_WIRE_VERSION {
        return Err(ReplicationWireError::UnsupportedVersion(header[4]));
    }
    let body = &bytes[HEADER_BYTES..];
    match header[5] {
        KIND_CLOCK_SAMPLE => ClockSample::decode(body).map(ReplicationMessage::ClockSample),
        KIND_CLOCK_PROBE => {
            let mut cursor = Cursor::new(body);
            let nonce = NonZeroU64::new(cursor.read_u64()?).ok_or(ReplicationWireError::InvalidClock)?;
            cursor.finish()?;
            Ok(ReplicationMessage::ClockProbe(nonce))
        }
        KIND_RPC => crate::rpc::ScriptRpcCall::decode(body)
            .map(ReplicationMessage::Rpc)
            .map_err(|error| ReplicationWireError::InvalidRpc(error.to_string())),
        KIND_SCHEMA_OFFER => decode_schema(body).map(ReplicationMessage::SchemaOffer),
        KIND_SCHEMA_ACCEPT => decode_schema(body).map(ReplicationMessage::SchemaAccept),
        KIND_SNAPSHOT => decode_snapshot(body).map(ReplicationMessage::Snapshot),
        KIND_ACK => {
            let mut cursor = Cursor::new(body);
            let sequence = NonZeroU64::new(cursor.read_u64()?).ok_or(ReplicationWireError::ZeroSequence)?;
            cursor.finish()?;
            Ok(ReplicationMessage::Ack(ReplicationAck::new(sequence)))
        }
        KIND_INITIAL_COMPLETE | KIND_INITIAL_READY => {
            let mut cursor = Cursor::new(body);
            let sequence = NonZeroU64::new(cursor.read_u64()?);
            cursor.finish()?;
            Ok(if header[5] == KIND_INITIAL_COMPLETE {
                ReplicationMessage::InitialStateComplete(sequence)
            } else {
                ReplicationMessage::InitialStateReady(sequence)
            })
        }
        kind => Err(ReplicationWireError::UnknownKind(kind)),
    }
}

fn encode_schema<T: crate::NetMessage>(output: &mut Vec<u8>, value: &T) -> Result<(), ReplicationWireError> {
    let bytes =
        crate::core::wire::encode(value).map_err(|error| ReplicationWireError::InvalidSchema(error.to_string()))?;
    checked_extend(output, &bytes)
}

fn decode_schema<T>(bytes: &[u8]) -> Result<T, ReplicationWireError>
where
    T: crate::NetMessage,
{
    if bytes.len() > MAX_APPLICATION_PAYLOAD_BYTES {
        return Err(ReplicationWireError::PayloadLimit);
    }
    crate::core::wire::decode(bytes).map_err(|error| ReplicationWireError::InvalidSchema(error.to_string()))
}

fn validate_structural_ids(identities: &[NetworkEntityId], kind: &'static str) -> Result<(), ReplicationWireError> {
    for index in 1..identities.len() {
        if identities[index - 1] >= identities[index] {
            return Err(ReplicationWireError::UnsortedStructuralIdentity { kind, index });
        }
    }
    Ok(())
}

fn validate_script_removals(removals: &[NetworkScriptKey]) -> Result<(), ReplicationWireError> {
    for index in 1..removals.len() {
        if removals[index - 1] >= removals[index] {
            return Err(ReplicationWireError::UnsortedScriptRemoval { index });
        }
    }
    Ok(())
}

fn write_count(output: &mut Vec<u8>, count: usize) -> Result<(), ReplicationWireError> {
    let count = u32::try_from(count).map_err(|_| ReplicationWireError::LengthOverflow)?;
    output.extend_from_slice(&count.to_le_bytes());
    Ok(())
}

fn checked_extend(output: &mut Vec<u8>, bytes: &[u8]) -> Result<(), ReplicationWireError> {
    let next = output
        .len()
        .checked_add(bytes.len())
        .ok_or(ReplicationWireError::LengthOverflow)?;
    if next > MAX_APPLICATION_PAYLOAD_BYTES {
        return Err(ReplicationWireError::PayloadLimit);
    }
    output.extend_from_slice(bytes);
    Ok(())
}

struct Cursor<'a>(ByteReader<'a>);

impl<'a> Cursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self(ByteReader::new(bytes))
    }

    fn read_u32(&mut self) -> Result<u32, ReplicationWireError> {
        self.0.read_u32().map_err(|_| ReplicationWireError::Truncated)
    }

    fn read_u64(&mut self) -> Result<u64, ReplicationWireError> {
        self.0.read_u64().map_err(|_| ReplicationWireError::Truncated)
    }

    fn read_count(&mut self, maximum: usize, limit_error: ReplicationWireError) -> Result<usize, ReplicationWireError> {
        let count = self.read_u32()? as usize;
        if count > maximum {
            return Err(limit_error);
        }
        Ok(count)
    }

    fn read_identities(&mut self, count: usize) -> Result<Vec<NetworkEntityId>, ReplicationWireError> {
        let required = count.checked_mul(8).ok_or(ReplicationWireError::LengthOverflow)?;
        if self.remaining() < required {
            return Err(ReplicationWireError::Truncated);
        }
        let mut identities = Vec::with_capacity(count);
        for _ in 0..count {
            let raw = self.read_u64()?;
            identities.push(NetworkEntityId::new(raw).ok_or(ReplicationWireError::InvalidHeader)?);
        }
        Ok(identities)
    }

    /// Reads `count` scripts, each behind its varint length.
    fn read_scripts(&mut self, count: usize) -> Result<Vec<Vec<u8>>, ReplicationWireError> {
        if self.remaining() < count * MIN_SCRIPT_BYTES {
            return Err(ReplicationWireError::Truncated);
        }
        let mut reader = NetReader::new(self.read_bytes(self.remaining())?);
        let mut scripts = Vec::with_capacity(count);
        for _ in 0..count {
            let length = reader.read_seq_len().map_err(|_| {
                if reader.truncated {
                    ReplicationWireError::Truncated
                } else {
                    ReplicationWireError::LengthOverflow
                }
            })?;
            if length > MAX_APPLICATION_PAYLOAD_BYTES {
                return Err(ReplicationWireError::PayloadLimit);
            }
            if length == 0 {
                return Err(ReplicationWireError::EmptyScriptSnapshot);
            }
            scripts.push(
                reader
                    .take(length)
                    .map_err(|_| ReplicationWireError::Truncated)?
                    .to_vec(),
            );
        }
        *self = Self::new(
            reader
                .take(reader.remaining())
                .map_err(|_| ReplicationWireError::Truncated)?,
        );
        Ok(scripts)
    }

    fn read_bytes(&mut self, length: usize) -> Result<&'a [u8], ReplicationWireError> {
        self.0.read_bytes(length).map_err(|error| match error {
            BinaryError::Length { .. } => ReplicationWireError::LengthOverflow,
            _ => ReplicationWireError::Truncated,
        })
    }

    fn read_array<const N: usize>(&mut self) -> Result<[u8; N], ReplicationWireError> {
        self.0.read_array::<N>().map_err(|_| ReplicationWireError::Truncated)
    }

    fn remaining(&self) -> usize {
        self.0.remaining()
    }

    fn finish(self) -> Result<(), ReplicationWireError> {
        self.0.finish().map_err(|_| ReplicationWireError::TrailingBytes)
    }
}

#[cfg(test)]
#[path = "../tests/replication/wire/mod.rs"]
mod tests;

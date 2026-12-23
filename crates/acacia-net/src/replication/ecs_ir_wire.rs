use std::collections::HashSet;
use std::num::NonZeroU64;
use std::ops::RangeInclusive;

use acacia_binary::{BinaryError, binary_io::ByteReader};

use super::ecs_ir_ownership::EcsIrEntityOwner;
use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
use crate::core::net_serializable::NetReader;
use crate::replication::entity::NetworkEntityId;
use crate::replication::schema::{ScriptSchemaAccept, ScriptSchemaOffer};

mod snapshot;
use snapshot::{decode_snapshot, encode_snapshot};
mod input;
pub use input::EcsIrInputAck;
mod clock;
pub use clock::{EcsIrClockSample, EcsIrSnapshotTime};
mod node;
pub use node::{EcsIrNode, EcsIrNodeSource};

pub const MAX_SCRIPT_SNAPSHOTS_PER_BATCH: usize = 16_384;
pub const MAX_STRUCTURAL_ENTITIES_PER_MESSAGE: usize = 65_536;

const MAGIC: [u8; 4] = *b"ACIR";
const ECS_IR_WIRE_VERSION: u8 = 0;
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
pub enum EcsIrMessage {
    SchemaOffer(ScriptSchemaOffer),
    SchemaAccept(ScriptSchemaAccept),
    Snapshot(EcsIrSnapshotBatch),
    Ack(EcsIrAck),
    InitialStateComplete(Option<NonZeroU64>),
    InitialStateReady(Option<NonZeroU64>),
    Rpc(crate::rpc::ScriptRpcCall),
    ClockProbe(NonZeroU64),
    ClockSample(EcsIrClockSample),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EcsIrAck {
    sequence: NonZeroU64,
}

impl EcsIrAck {
    pub const fn new(sequence: NonZeroU64) -> Self {
        Self { sequence }
    }

    pub const fn sequence(self) -> NonZeroU64 {
        self.sequence
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EcsIrSnapshotBatch {
    sequence: NonZeroU64,
    time: EcsIrSnapshotTime,
    spawns: Vec<NetworkEntityId>,
    despawns: Vec<NetworkEntityId>,
    removed_scripts: Vec<EcsIrScriptKey>,
    scripts: Vec<Vec<u8>>,
    owners: Vec<EcsIrEntityOwner>,
    nodes: Vec<EcsIrNode>,
    input_acks: Vec<EcsIrInputAck>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct EcsIrScriptKey {
    entity: NetworkEntityId,
    script_type_id: NonZeroU64,
}

impl EcsIrScriptKey {
    pub fn new(entity: NetworkEntityId, script_type_id: u64) -> Result<Self, EcsIrWireError> {
        let script_type_id = NonZeroU64::new(script_type_id).ok_or(EcsIrWireError::ZeroScriptTypeIdentity)?;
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

impl EcsIrSnapshotBatch {
    pub fn new(
        sequence: NonZeroU64,
        time: EcsIrSnapshotTime,
        spawns: Vec<NetworkEntityId>,
        despawns: Vec<NetworkEntityId>,
        removed_scripts: Vec<EcsIrScriptKey>,
        scripts: Vec<Vec<u8>>,
    ) -> Result<Self, EcsIrWireError> {
        validate_structural_ids(&spawns, "spawn")?;
        validate_structural_ids(&despawns, "despawn")?;
        if spawns.len().saturating_add(despawns.len()) > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE {
            return Err(EcsIrWireError::StructuralLimit);
        }
        let spawned = spawns.iter().copied().collect::<HashSet<_>>();
        if despawns.iter().any(|id| spawned.contains(id)) {
            return Err(EcsIrWireError::ConflictingStructuralIdentity);
        }
        validate_script_removals(&removed_scripts)?;
        let despawned = despawns.iter().copied().collect::<HashSet<_>>();
        if removed_scripts
            .iter()
            .any(|key| despawned.contains(&key.entity) || spawned.contains(&key.entity))
        {
            return Err(EcsIrWireError::RedundantScriptRemoval);
        }
        if removed_scripts.len().saturating_add(scripts.len()) > MAX_SCRIPT_SNAPSHOTS_PER_BATCH {
            return Err(EcsIrWireError::ScriptLimit);
        }
        if scripts.iter().any(Vec::is_empty) {
            return Err(EcsIrWireError::EmptyScriptSnapshot);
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

    pub fn with_owners(mut self, owners: Vec<EcsIrEntityOwner>) -> Result<Self, EcsIrWireError> {
        if owners.len() > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE {
            return Err(EcsIrWireError::StructuralLimit);
        }
        for (index, owner) in owners.iter().enumerate() {
            if index > 0 && owners[index - 1].entity() >= owner.entity() {
                return Err(EcsIrWireError::UnsortedStructuralIdentity { kind: "owner", index });
            }
            if self.despawns.binary_search(&owner.entity()).is_ok() {
                return Err(EcsIrWireError::OwnerForDespawn);
            }
        }
        self.owners = owners;
        Ok(self)
    }

    pub fn with_input_acks(mut self, acks: Vec<EcsIrInputAck>) -> Result<Self, EcsIrWireError> {
        input::validate(&self, &acks)?;
        self.input_acks = acks;
        Ok(self)
    }

    pub fn input_acks(&self) -> &[EcsIrInputAck] {
        &self.input_acks
    }

    pub fn owners(&self) -> &[EcsIrEntityOwner] {
        &self.owners
    }

    pub fn with_nodes(mut self, nodes: Vec<EcsIrNode>) -> Result<Self, EcsIrWireError> {
        if nodes.len() > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE {
            return Err(EcsIrWireError::StructuralLimit);
        }
        for (index, node) in nodes.iter().enumerate() {
            if index > 0 && nodes[index - 1].entity >= node.entity {
                return Err(EcsIrWireError::UnsortedStructuralIdentity { kind: "node", index });
            }
            if self.spawns.binary_search(&node.entity).is_err() {
                return Err(EcsIrWireError::NodeWithoutSpawn);
            }
        }
        node::validate_nodes(&nodes, &self.despawns)?;
        self.nodes = nodes;
        Ok(self)
    }

    pub fn nodes(&self) -> &[EcsIrNode] {
        &self.nodes
    }

    pub const fn sequence(&self) -> NonZeroU64 {
        self.sequence
    }

    pub const fn time(&self) -> EcsIrSnapshotTime {
        self.time
    }

    pub fn spawns(&self) -> &[NetworkEntityId] {
        &self.spawns
    }

    pub fn despawns(&self) -> &[NetworkEntityId] {
        &self.despawns
    }

    pub fn removed_scripts(&self) -> &[EcsIrScriptKey] {
        &self.removed_scripts
    }

    pub fn scripts(&self) -> &[Vec<u8>] {
        &self.scripts
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum EcsIrWireError {
    #[error("ECS IR input acknowledgment requires a matching script snapshot and nonzero owner")]
    InvalidInputAck,
    #[error("ECS IR clock nonce and step must be nonzero")]
    InvalidClock,
    #[error("ECS IR node source must identify a complete asset instance in the same batch")]
    InvalidNodeSource,
    #[error("ECS IR node pose is invalid or disagrees with its dimension")]
    InvalidNodePose,
    #[error("ECS IR node parent is invalid")]
    InvalidNodeParent,
    #[error("ECS IR payload exceeds the transport limit")]
    PayloadLimit,
    #[error("ECS IR payload has an invalid header")]
    InvalidHeader,
    #[error("ECS IR payload: unsupported version {0}; expected {ECS_IR_WIRE_VERSION}")]
    UnsupportedVersion(u8),
    #[error("ECS IR payload uses unknown message kind {0}")]
    UnknownKind(u8),
    #[error("ECS IR payload is truncated")]
    Truncated,
    #[error("ECS IR payload has trailing bytes")]
    TrailingBytes,
    #[error("ECS IR schema payload is invalid: {0}")]
    InvalidSchema(String),
    #[error("ECS IR snapshot sequence must be nonzero")]
    ZeroSequence,
    #[error("ECS IR structural entity limit exceeded")]
    StructuralLimit,
    #[error("ECS IR script snapshot limit exceeded")]
    ScriptLimit,
    #[error("ECS IR {kind} identities are not strictly sorted at index {index}")]
    UnsortedStructuralIdentity { kind: &'static str, index: usize },
    #[error("ECS IR snapshot both spawns and despawns one identity")]
    ConflictingStructuralIdentity,
    #[error("ECS IR script type identity must be nonzero")]
    ZeroScriptTypeIdentity,
    #[error("ECS IR owner identity must be nonzero; use None for server ownership")]
    ZeroOwnerIdentity,
    #[error("ECS IR ownership update targets a despawned entity")]
    OwnerForDespawn,
    #[error("ECS IR node metadata requires a spawn in the same batch")]
    NodeWithoutSpawn,
    #[error("ECS IR node has an invalid dimension")]
    InvalidNodeDimension,
    #[error("ECS IR script removals are not strictly sorted at index {index}")]
    UnsortedScriptRemoval { index: usize },
    #[error("ECS IR script removal conflicts with an entity structural change")]
    RedundantScriptRemoval,
    #[error("ECS IR script snapshot is empty")]
    EmptyScriptSnapshot,
    #[error("ECS IR encoded length overflows its wire field")]
    LengthOverflow,
    #[error("ECS IR entity RPC is invalid: {0}")]
    InvalidRpc(String),
}

pub fn encode_ecs_ir_message(message: &EcsIrMessage) -> Result<Vec<u8>, EcsIrWireError> {
    let mut output = Vec::with_capacity(HEADER_BYTES + 64);
    output.extend_from_slice(&MAGIC);
    output.push(ECS_IR_WIRE_VERSION);
    output.push(match message {
        EcsIrMessage::SchemaOffer(_) => KIND_SCHEMA_OFFER,
        EcsIrMessage::SchemaAccept(_) => KIND_SCHEMA_ACCEPT,
        EcsIrMessage::Snapshot(_) => KIND_SNAPSHOT,
        EcsIrMessage::Ack(_) => KIND_ACK,
        EcsIrMessage::InitialStateComplete(_) => KIND_INITIAL_COMPLETE,
        EcsIrMessage::InitialStateReady(_) => KIND_INITIAL_READY,
        EcsIrMessage::Rpc(_) => KIND_RPC,
        EcsIrMessage::ClockProbe(_) => KIND_CLOCK_PROBE,
        EcsIrMessage::ClockSample(_) => KIND_CLOCK_SAMPLE,
    });
    output.extend_from_slice(&0_u16.to_le_bytes());

    match message {
        EcsIrMessage::SchemaOffer(offer) => encode_schema(&mut output, offer)?,
        EcsIrMessage::SchemaAccept(accept) => encode_schema(&mut output, accept)?,
        EcsIrMessage::Snapshot(batch) => encode_snapshot(&mut output, batch)?,
        EcsIrMessage::Ack(ack) => output.extend_from_slice(&ack.sequence.get().to_le_bytes()),
        EcsIrMessage::Rpc(call) => checked_extend(&mut output, &call.encode())?,
        EcsIrMessage::ClockProbe(nonce) => output.extend_from_slice(&nonce.get().to_le_bytes()),
        EcsIrMessage::ClockSample(sample) => sample.encode(&mut output),
        EcsIrMessage::InitialStateComplete(sequence) | EcsIrMessage::InitialStateReady(sequence) => {
            output.extend_from_slice(&sequence.map_or(0, NonZeroU64::get).to_le_bytes())
        }
    }
    if output.len() > MAX_APPLICATION_PAYLOAD_BYTES {
        return Err(EcsIrWireError::PayloadLimit);
    }
    Ok(output)
}

pub fn decode_ecs_ir_message(bytes: &[u8]) -> Result<EcsIrMessage, EcsIrWireError> {
    if bytes.len() > MAX_APPLICATION_PAYLOAD_BYTES {
        return Err(EcsIrWireError::PayloadLimit);
    }
    let header = bytes.get(..HEADER_BYTES).ok_or(EcsIrWireError::Truncated)?;
    if header[..4] != MAGIC || header[6..8] != [0, 0] {
        return Err(EcsIrWireError::InvalidHeader);
    }
    if header[4] != ECS_IR_WIRE_VERSION {
        return Err(EcsIrWireError::UnsupportedVersion(header[4]));
    }
    let body = &bytes[HEADER_BYTES..];
    match header[5] {
        KIND_CLOCK_SAMPLE => EcsIrClockSample::decode(body).map(EcsIrMessage::ClockSample),
        KIND_CLOCK_PROBE => {
            let mut cursor = Cursor::new(body);
            let nonce = NonZeroU64::new(cursor.read_u64()?).ok_or(EcsIrWireError::InvalidClock)?;
            cursor.finish()?;
            Ok(EcsIrMessage::ClockProbe(nonce))
        }
        KIND_RPC => crate::rpc::ScriptRpcCall::decode(body)
            .map(EcsIrMessage::Rpc)
            .map_err(|error| EcsIrWireError::InvalidRpc(error.to_string())),
        KIND_SCHEMA_OFFER => decode_schema(body).map(EcsIrMessage::SchemaOffer),
        KIND_SCHEMA_ACCEPT => decode_schema(body).map(EcsIrMessage::SchemaAccept),
        KIND_SNAPSHOT => decode_snapshot(body).map(EcsIrMessage::Snapshot),
        KIND_ACK => {
            let mut cursor = Cursor::new(body);
            let sequence = NonZeroU64::new(cursor.read_u64()?).ok_or(EcsIrWireError::ZeroSequence)?;
            cursor.finish()?;
            Ok(EcsIrMessage::Ack(EcsIrAck::new(sequence)))
        }
        KIND_INITIAL_COMPLETE | KIND_INITIAL_READY => {
            let mut cursor = Cursor::new(body);
            let sequence = NonZeroU64::new(cursor.read_u64()?);
            cursor.finish()?;
            Ok(if header[5] == KIND_INITIAL_COMPLETE {
                EcsIrMessage::InitialStateComplete(sequence)
            } else {
                EcsIrMessage::InitialStateReady(sequence)
            })
        }
        kind => Err(EcsIrWireError::UnknownKind(kind)),
    }
}

fn encode_schema<T: crate::NetMessage>(output: &mut Vec<u8>, value: &T) -> Result<(), EcsIrWireError> {
    let bytes = crate::core::wire::encode(value).map_err(|error| EcsIrWireError::InvalidSchema(error.to_string()))?;
    checked_extend(output, &bytes)
}

fn decode_schema<T>(bytes: &[u8]) -> Result<T, EcsIrWireError>
where
    T: crate::NetMessage,
{
    if bytes.len() > MAX_APPLICATION_PAYLOAD_BYTES {
        return Err(EcsIrWireError::PayloadLimit);
    }
    crate::core::wire::decode(bytes).map_err(|error| EcsIrWireError::InvalidSchema(error.to_string()))
}

fn validate_structural_ids(identities: &[NetworkEntityId], kind: &'static str) -> Result<(), EcsIrWireError> {
    for index in 1..identities.len() {
        if identities[index - 1] >= identities[index] {
            return Err(EcsIrWireError::UnsortedStructuralIdentity { kind, index });
        }
    }
    Ok(())
}

fn validate_script_removals(removals: &[EcsIrScriptKey]) -> Result<(), EcsIrWireError> {
    for index in 1..removals.len() {
        if removals[index - 1] >= removals[index] {
            return Err(EcsIrWireError::UnsortedScriptRemoval { index });
        }
    }
    Ok(())
}

fn write_count(output: &mut Vec<u8>, count: usize) -> Result<(), EcsIrWireError> {
    let count = u32::try_from(count).map_err(|_| EcsIrWireError::LengthOverflow)?;
    output.extend_from_slice(&count.to_le_bytes());
    Ok(())
}

fn checked_extend(output: &mut Vec<u8>, bytes: &[u8]) -> Result<(), EcsIrWireError> {
    let next = output
        .len()
        .checked_add(bytes.len())
        .ok_or(EcsIrWireError::LengthOverflow)?;
    if next > MAX_APPLICATION_PAYLOAD_BYTES {
        return Err(EcsIrWireError::PayloadLimit);
    }
    output.extend_from_slice(bytes);
    Ok(())
}

struct Cursor<'a>(ByteReader<'a>);

impl<'a> Cursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self(ByteReader::new(bytes))
    }

    fn read_u32(&mut self) -> Result<u32, EcsIrWireError> {
        self.0.read_u32().map_err(|_| EcsIrWireError::Truncated)
    }

    fn read_u64(&mut self) -> Result<u64, EcsIrWireError> {
        self.0.read_u64().map_err(|_| EcsIrWireError::Truncated)
    }

    fn read_count(&mut self, maximum: usize, limit_error: EcsIrWireError) -> Result<usize, EcsIrWireError> {
        let count = self.read_u32()? as usize;
        if count > maximum {
            return Err(limit_error);
        }
        Ok(count)
    }

    fn read_identities(&mut self, count: usize) -> Result<Vec<NetworkEntityId>, EcsIrWireError> {
        let required = count.checked_mul(8).ok_or(EcsIrWireError::LengthOverflow)?;
        if self.remaining() < required {
            return Err(EcsIrWireError::Truncated);
        }
        let mut identities = Vec::with_capacity(count);
        for _ in 0..count {
            let raw = self.read_u64()?;
            identities.push(NetworkEntityId::new(raw).ok_or(EcsIrWireError::InvalidHeader)?);
        }
        Ok(identities)
    }

    /// Reads `count` scripts, each behind its varint length.
    fn read_scripts(&mut self, count: usize) -> Result<Vec<Vec<u8>>, EcsIrWireError> {
        if self.remaining() < count * MIN_SCRIPT_BYTES {
            return Err(EcsIrWireError::Truncated);
        }
        let mut reader = NetReader::new(self.read_bytes(self.remaining())?);
        let mut scripts = Vec::with_capacity(count);
        for _ in 0..count {
            let length = reader.read_seq_len().map_err(|_| {
                if reader.truncated {
                    EcsIrWireError::Truncated
                } else {
                    EcsIrWireError::LengthOverflow
                }
            })?;
            if length > MAX_APPLICATION_PAYLOAD_BYTES {
                return Err(EcsIrWireError::PayloadLimit);
            }
            if length == 0 {
                return Err(EcsIrWireError::EmptyScriptSnapshot);
            }
            scripts.push(reader.take(length).map_err(|_| EcsIrWireError::Truncated)?.to_vec());
        }
        *self = Self::new(reader.take(reader.remaining()).map_err(|_| EcsIrWireError::Truncated)?);
        Ok(scripts)
    }

    fn read_bytes(&mut self, length: usize) -> Result<&'a [u8], EcsIrWireError> {
        self.0.read_bytes(length).map_err(|error| match error {
            BinaryError::Length { .. } => EcsIrWireError::LengthOverflow,
            _ => EcsIrWireError::Truncated,
        })
    }

    fn read_array<const N: usize>(&mut self) -> Result<[u8; N], EcsIrWireError> {
        self.0.read_array::<N>().map_err(|_| EcsIrWireError::Truncated)
    }

    fn remaining(&self) -> usize {
        self.0.remaining()
    }

    fn finish(self) -> Result<(), EcsIrWireError> {
        self.0.finish().map_err(|_| EcsIrWireError::TrailingBytes)
    }
}

#[cfg(test)]
#[path = "../tests/replication/ecs_ir_wire/mod.rs"]
mod tests;

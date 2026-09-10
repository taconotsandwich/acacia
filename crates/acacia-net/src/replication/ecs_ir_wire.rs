use std::collections::HashSet;
use std::num::NonZeroU64;

use super::ecs_ir_ownership::EcsIrEntityOwner;
use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
use crate::replication::entity::NetworkEntityId;
use crate::replication::schema::{ScriptSchemaAccept, ScriptSchemaOffer};
use crate::replication::wire::MAX_STRUCTURAL_ENTITIES_PER_MESSAGE;

mod clock;
pub use clock::EcsIrClockSample;
mod node;
pub use node::{EcsIrNode, EcsIrNodeSource};

pub const MAX_SCRIPT_SNAPSHOTS_PER_BATCH: usize = 16_384;

const MAGIC: [u8; 4] = *b"ACIR";
const ECS_IR_WIRE_VERSION: u8 = 5;
const HEADER_BYTES: usize = 8;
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
    spawns: Vec<NetworkEntityId>,
    despawns: Vec<NetworkEntityId>,
    removed_scripts: Vec<EcsIrScriptKey>,
    scripts: Vec<Vec<u8>>,
    owners: Vec<EcsIrEntityOwner>,
    nodes: Vec<EcsIrNode>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct EcsIrScriptKey {
    entity: NetworkEntityId,
    script_type_id: NonZeroU64,
}

impl EcsIrScriptKey {
    pub fn new(entity: NetworkEntityId, script_type_id: u64) -> Result<Self, EcsIrWireError> {
        let script_type_id =
            NonZeroU64::new(script_type_id).ok_or(EcsIrWireError::ZeroScriptTypeIdentity)?;
        Ok(Self {
            entity,
            script_type_id,
        })
    }

    pub const fn entity(self) -> NetworkEntityId {
        self.entity
    }

    pub const fn script_type_id(self) -> u64 {
        self.script_type_id.get()
    }
}

impl EcsIrSnapshotBatch {
    pub fn new(
        sequence: NonZeroU64,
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
            spawns,
            despawns,
            removed_scripts,
            scripts,
            owners: Vec::new(),
            nodes: Vec::new(),
        })
    }

    pub fn with_owners(mut self, owners: Vec<EcsIrEntityOwner>) -> Result<Self, EcsIrWireError> {
        if owners.len() > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE {
            return Err(EcsIrWireError::StructuralLimit);
        }
        for (index, owner) in owners.iter().enumerate() {
            if index > 0 && owners[index - 1].entity() >= owner.entity() {
                return Err(EcsIrWireError::UnsortedStructuralIdentity {
                    kind: "owner",
                    index,
                });
            }
            if self.despawns.binary_search(&owner.entity()).is_ok() {
                return Err(EcsIrWireError::OwnerForDespawn);
            }
        }
        self.owners = owners;
        Ok(self)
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
                return Err(EcsIrWireError::UnsortedStructuralIdentity {
                    kind: "node",
                    index,
                });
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
    #[error("ECS IR payload uses unsupported version {0}")]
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
        EcsIrMessage::InitialStateComplete(sequence)
        | EcsIrMessage::InitialStateReady(sequence) => {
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
            let sequence =
                NonZeroU64::new(cursor.read_u64()?).ok_or(EcsIrWireError::ZeroSequence)?;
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

fn encode_schema<T: serde::Serialize>(
    output: &mut Vec<u8>,
    value: &T,
) -> Result<(), EcsIrWireError> {
    let bytes = postcard::to_allocvec(value)
        .map_err(|error| EcsIrWireError::InvalidSchema(error.to_string()))?;
    checked_extend(output, &bytes)
}

fn decode_schema<T>(bytes: &[u8]) -> Result<T, EcsIrWireError>
where
    T: serde::de::DeserializeOwned,
{
    if bytes.len() > MAX_APPLICATION_PAYLOAD_BYTES {
        return Err(EcsIrWireError::PayloadLimit);
    }
    let (value, rest) = postcard::take_from_bytes(bytes)
        .map_err(|error| EcsIrWireError::InvalidSchema(error.to_string()))?;
    let read = bytes.len() - rest.len();
    if read != bytes.len() {
        return Err(EcsIrWireError::InvalidSchema(format!(
            "schema payload has {} trailing byte(s)",
            bytes.len() - read
        )));
    }
    Ok(value)
}

fn encode_snapshot(output: &mut Vec<u8>, batch: &EcsIrSnapshotBatch) -> Result<(), EcsIrWireError> {
    output.extend_from_slice(&batch.sequence.get().to_le_bytes());
    write_count(output, batch.spawns.len())?;
    for id in &batch.spawns {
        output.extend_from_slice(&id.get().to_le_bytes());
    }
    write_count(output, batch.despawns.len())?;
    for id in &batch.despawns {
        output.extend_from_slice(&id.get().to_le_bytes());
    }
    write_count(output, batch.removed_scripts.len())?;
    for removal in &batch.removed_scripts {
        output.extend_from_slice(&removal.entity.get().to_le_bytes());
        output.extend_from_slice(&removal.script_type_id.get().to_le_bytes());
    }
    write_count(output, batch.scripts.len())?;
    for script in &batch.scripts {
        write_count(output, script.len())?;
        checked_extend(output, script)?;
    }
    write_count(output, batch.owners.len())?;
    for owner in &batch.owners {
        output.extend_from_slice(&owner.entity().get().to_le_bytes());
        output.extend_from_slice(&owner.owner().map_or(0, |owner| owner.0).to_le_bytes());
    }
    write_count(output, batch.nodes.len())?;
    for node in &batch.nodes {
        node.encode(output);
    }
    Ok(())
}

fn decode_snapshot(bytes: &[u8]) -> Result<EcsIrSnapshotBatch, EcsIrWireError> {
    let mut cursor = Cursor::new(bytes);
    let sequence = NonZeroU64::new(cursor.read_u64()?).ok_or(EcsIrWireError::ZeroSequence)?;
    let spawn_count = cursor.read_count(
        MAX_STRUCTURAL_ENTITIES_PER_MESSAGE,
        EcsIrWireError::StructuralLimit,
    )?;
    let spawns = cursor.read_identities(spawn_count)?;
    let remaining_structural = MAX_STRUCTURAL_ENTITIES_PER_MESSAGE
        .checked_sub(spawn_count)
        .ok_or(EcsIrWireError::StructuralLimit)?;
    let despawn_count = cursor.read_count(remaining_structural, EcsIrWireError::StructuralLimit)?;
    let despawns = cursor.read_identities(despawn_count)?;
    let removal_count =
        cursor.read_count(MAX_SCRIPT_SNAPSHOTS_PER_BATCH, EcsIrWireError::ScriptLimit)?;
    let required_removal_bytes = removal_count
        .checked_mul(16)
        .ok_or(EcsIrWireError::LengthOverflow)?;
    if cursor.remaining() < required_removal_bytes {
        return Err(EcsIrWireError::Truncated);
    }
    let mut removed_scripts = Vec::with_capacity(removal_count);
    for _ in 0..removal_count {
        let entity =
            NetworkEntityId::new(cursor.read_u64()?).ok_or(EcsIrWireError::InvalidHeader)?;
        removed_scripts.push(EcsIrScriptKey::new(entity, cursor.read_u64()?)?);
    }
    let remaining_scripts = MAX_SCRIPT_SNAPSHOTS_PER_BATCH
        .checked_sub(removal_count)
        .ok_or(EcsIrWireError::ScriptLimit)?;
    let script_count = cursor.read_count(remaining_scripts, EcsIrWireError::ScriptLimit)?;
    let mut scripts = Vec::with_capacity(script_count);
    for _ in 0..script_count {
        let length =
            cursor.read_count(MAX_APPLICATION_PAYLOAD_BYTES, EcsIrWireError::PayloadLimit)?;
        if length == 0 {
            return Err(EcsIrWireError::EmptyScriptSnapshot);
        }
        scripts.push(cursor.read_bytes(length)?.to_vec());
    }
    let owner_count = cursor.read_count(
        MAX_STRUCTURAL_ENTITIES_PER_MESSAGE,
        EcsIrWireError::StructuralLimit,
    )?;
    if cursor.remaining() < owner_count * 16 {
        return Err(EcsIrWireError::Truncated);
    }
    let mut owners = Vec::with_capacity(owner_count);
    for _ in 0..owner_count {
        let entity =
            NetworkEntityId::new(cursor.read_u64()?).ok_or(EcsIrWireError::InvalidHeader)?;
        let raw = cursor.read_u64()?;
        let owner = (raw != 0).then_some(crate::core::net::ConnectionId(raw));
        owners.push(EcsIrEntityOwner::new(entity, owner)?);
    }
    let node_count = cursor.read_count(
        MAX_STRUCTURAL_ENTITIES_PER_MESSAGE,
        EcsIrWireError::StructuralLimit,
    )?;
    if cursor.remaining() < node_count * 19 {
        return Err(EcsIrWireError::Truncated);
    }
    let mut nodes = Vec::with_capacity(node_count);
    for _ in 0..node_count {
        nodes.push(EcsIrNode::decode(&mut cursor)?);
    }
    cursor.finish()?;
    EcsIrSnapshotBatch::new(sequence, spawns, despawns, removed_scripts, scripts)?
        .with_owners(owners)?
        .with_nodes(nodes)
}

fn validate_structural_ids(
    identities: &[NetworkEntityId],
    kind: &'static str,
) -> Result<(), EcsIrWireError> {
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

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn read_u32(&mut self) -> Result<u32, EcsIrWireError> {
        let bytes = self.read_array::<4>()?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn read_u64(&mut self) -> Result<u64, EcsIrWireError> {
        let bytes = self.read_array::<8>()?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn read_count(
        &mut self,
        maximum: usize,
        limit_error: EcsIrWireError,
    ) -> Result<usize, EcsIrWireError> {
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

    fn read_bytes(&mut self, length: usize) -> Result<&'a [u8], EcsIrWireError> {
        let end = self
            .offset
            .checked_add(length)
            .ok_or(EcsIrWireError::LengthOverflow)?;
        let bytes = self
            .bytes
            .get(self.offset..end)
            .ok_or(EcsIrWireError::Truncated)?;
        self.offset = end;
        Ok(bytes)
    }

    fn read_array<const N: usize>(&mut self) -> Result<[u8; N], EcsIrWireError> {
        self.read_bytes(N)?
            .try_into()
            .map_err(|_| EcsIrWireError::Truncated)
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.offset
    }

    fn finish(self) -> Result<(), EcsIrWireError> {
        if self.offset == self.bytes.len() {
            Ok(())
        } else {
            Err(EcsIrWireError::TrailingBytes)
        }
    }
}

#[cfg(test)]
#[path = "../tests/replication/ecs_ir_wire/mod.rs"]
mod tests;

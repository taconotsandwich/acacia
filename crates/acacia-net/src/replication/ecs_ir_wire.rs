use std::collections::HashSet;
use std::num::NonZeroU64;

use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
use crate::replication::entity::NetworkEntityId;
use crate::replication::schema::{ScriptSchemaAccept, ScriptSchemaOffer};
use crate::replication::wire::MAX_STRUCTURAL_ENTITIES_PER_MESSAGE;

pub const MAX_SCRIPT_SNAPSHOTS_PER_BATCH: usize = 16_384;

const MAGIC: [u8; 4] = *b"ACIR";
const ECS_IR_WIRE_V1: u8 = 1;
const HEADER_BYTES: usize = 8;
const KIND_SCHEMA_OFFER: u8 = 1;
const KIND_SCHEMA_ACCEPT: u8 = 2;
const KIND_SNAPSHOT: u8 = 3;
const KIND_ACK: u8 = 4;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EcsIrMessage {
    SchemaOffer(ScriptSchemaOffer),
    SchemaAccept(ScriptSchemaAccept),
    Snapshot(EcsIrSnapshotBatch),
    Ack(EcsIrAck),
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EcsIrSnapshotBatch {
    sequence: NonZeroU64,
    spawns: Vec<NetworkEntityId>,
    despawns: Vec<NetworkEntityId>,
    removed_scripts: Vec<EcsIrScriptKey>,
    scripts: Vec<Vec<u8>>,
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
        })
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
    #[error("ECS IR payload exceeds the transport limit")]
    PayloadLimit,
    #[error("ECS IR payload has an invalid header")]
    InvalidHeader,
    #[error("ECS IR payload uses unsupported version {0}; expected v1")]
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
    #[error("ECS IR script removals are not strictly sorted at index {index}")]
    UnsortedScriptRemoval { index: usize },
    #[error("ECS IR script removal conflicts with an entity structural change")]
    RedundantScriptRemoval,
    #[error("ECS IR script snapshot is empty")]
    EmptyScriptSnapshot,
    #[error("ECS IR encoded length overflows its wire field")]
    LengthOverflow,
}

pub fn encode_ecs_ir_message(message: &EcsIrMessage) -> Result<Vec<u8>, EcsIrWireError> {
    let mut output = Vec::with_capacity(HEADER_BYTES + 64);
    output.extend_from_slice(&MAGIC);
    output.push(ECS_IR_WIRE_V1);
    output.push(match message {
        EcsIrMessage::SchemaOffer(_) => KIND_SCHEMA_OFFER,
        EcsIrMessage::SchemaAccept(_) => KIND_SCHEMA_ACCEPT,
        EcsIrMessage::Snapshot(_) => KIND_SNAPSHOT,
        EcsIrMessage::Ack(_) => KIND_ACK,
    });
    output.extend_from_slice(&0_u16.to_le_bytes());

    match message {
        EcsIrMessage::SchemaOffer(offer) => encode_schema(&mut output, offer)?,
        EcsIrMessage::SchemaAccept(accept) => encode_schema(&mut output, accept)?,
        EcsIrMessage::Snapshot(batch) => encode_snapshot(&mut output, batch)?,
        EcsIrMessage::Ack(ack) => output.extend_from_slice(&ack.sequence.get().to_le_bytes()),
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
    if header[4] != ECS_IR_WIRE_V1 {
        return Err(EcsIrWireError::UnsupportedVersion(header[4]));
    }
    let body = &bytes[HEADER_BYTES..];
    match header[5] {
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
    cursor.finish()?;
    EcsIrSnapshotBatch::new(sequence, spawns, despawns, removed_scripts, scripts)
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
mod tests {
    use super::*;
    use crate::replication::schema::{SchemaGeneration, ScriptReplicationSchema, ScriptSchemaRow};

    fn id(value: u64) -> NetworkEntityId {
        NetworkEntityId::new(value).unwrap()
    }

    #[test]
    fn every_message_kind_round_trips_exactly() {
        let schema = ScriptReplicationSchema::try_new(
            vec![ScriptSchemaRow::new(10, 20, 30)],
            acacia_scripting_core::ReferenceSchemaDigest::new(1),
        )
        .unwrap();
        let messages = [
            EcsIrMessage::SchemaOffer(ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema)),
            EcsIrMessage::SchemaAccept(ScriptSchemaAccept::new(
                SchemaGeneration::INITIAL,
                schema.digest(),
            )),
            EcsIrMessage::Snapshot(
                EcsIrSnapshotBatch::new(
                    NonZeroU64::new(1).unwrap(),
                    vec![id(1)],
                    vec![id(2)],
                    vec![EcsIrScriptKey::new(id(3), 10).unwrap()],
                    vec![b"script".to_vec()],
                )
                .unwrap(),
            ),
            EcsIrMessage::Ack(EcsIrAck::new(NonZeroU64::new(7).unwrap())),
        ];

        for message in messages {
            let bytes = encode_ecs_ir_message(&message).unwrap();
            assert_eq!(decode_ecs_ir_message(&bytes).unwrap(), message);
        }
    }

    #[test]
    fn structural_identities_are_sorted_unique_and_disjoint() {
        assert!(matches!(
            EcsIrSnapshotBatch::new(
                NonZeroU64::MIN,
                vec![id(2), id(1)],
                Vec::new(),
                Vec::new(),
                vec![vec![1]],
            ),
            Err(EcsIrWireError::UnsortedStructuralIdentity { .. })
        ));
        assert_eq!(
            EcsIrSnapshotBatch::new(
                NonZeroU64::MIN,
                vec![id(1)],
                vec![id(1)],
                Vec::new(),
                vec![vec![1]],
            ),
            Err(EcsIrWireError::ConflictingStructuralIdentity)
        );
        assert_eq!(
            EcsIrSnapshotBatch::new(
                NonZeroU64::MIN,
                Vec::new(),
                vec![id(1)],
                vec![EcsIrScriptKey::new(id(1), 10).unwrap()],
                Vec::new(),
            ),
            Err(EcsIrWireError::RedundantScriptRemoval)
        );
    }

    #[test]
    fn decoder_rejects_zero_sequence_and_trailing_data() {
        let mut ack =
            encode_ecs_ir_message(&EcsIrMessage::Ack(EcsIrAck::new(NonZeroU64::MIN))).unwrap();
        ack[HEADER_BYTES..HEADER_BYTES + 8].fill(0);
        assert_eq!(
            decode_ecs_ir_message(&ack),
            Err(EcsIrWireError::ZeroSequence)
        );

        let mut valid =
            encode_ecs_ir_message(&EcsIrMessage::Ack(EcsIrAck::new(NonZeroU64::MIN))).unwrap();
        valid.push(0);
        assert_eq!(
            decode_ecs_ir_message(&valid),
            Err(EcsIrWireError::TrailingBytes)
        );
    }

    #[test]
    fn decoder_rejects_tampered_schema_and_oversized_lengths() {
        let schema = ScriptReplicationSchema::try_new(
            vec![ScriptSchemaRow::new(10, 20, 30)],
            acacia_scripting_core::ReferenceSchemaDigest::new(1),
        )
        .unwrap();
        let schema_offer = ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema);
        let digest_offset = HEADER_BYTES
            + postcard::to_allocvec(&schema_offer.generation())
                .unwrap()
                .len();
        let mut offer = encode_ecs_ir_message(&EcsIrMessage::SchemaOffer(schema_offer)).unwrap();
        offer[digest_offset] ^= 1;
        assert!(matches!(
            decode_ecs_ir_message(&offer),
            Err(EcsIrWireError::InvalidSchema(_))
        ));

        let schema_offer = ScriptSchemaOffer::new(SchemaGeneration::INITIAL, &schema);
        let reference_digest_offset = HEADER_BYTES
            + postcard::to_allocvec(&schema_offer.generation())
                .unwrap()
                .len()
            + postcard::to_allocvec(&schema_offer.digest()).unwrap().len();
        let mut reference_digest =
            encode_ecs_ir_message(&EcsIrMessage::SchemaOffer(schema_offer)).unwrap();
        reference_digest[reference_digest_offset] ^= 1;
        assert!(matches!(
            decode_ecs_ir_message(&reference_digest),
            Err(EcsIrWireError::InvalidSchema(_))
        ));

        let mut snapshot = Vec::from(&b"ACIR\x01\x03\0\0"[..]);
        snapshot.extend_from_slice(&1_u64.to_le_bytes());
        snapshot.extend_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            decode_ecs_ir_message(&snapshot),
            Err(EcsIrWireError::StructuralLimit)
        );

        let mut script = Vec::from(&b"ACIR\x01\x03\0\0"[..]);
        script.extend_from_slice(&1_u64.to_le_bytes());
        script.extend_from_slice(&0_u32.to_le_bytes());
        script.extend_from_slice(&0_u32.to_le_bytes());
        script.extend_from_slice(&0_u32.to_le_bytes());
        script.extend_from_slice(&1_u32.to_le_bytes());
        script.extend_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            decode_ecs_ir_message(&script),
            Err(EcsIrWireError::PayloadLimit)
        );
    }
}

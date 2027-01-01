use std::num::{NonZeroU32, NonZeroU64};

use acacia_scripting_core::script_packet::{MAX_DYNAMIC_FIELD_BYTES, MAX_FIXED_BLOB_BYTES};

use super::super::entity::NetworkEntityId;
use super::apply::matching_schema;
use super::catalog::{ScriptFieldSchema, ScriptFieldStorage, ScriptRecordSchema, ScriptReplicationCatalog};
use super::error::{ScriptReplicationError, nonzero_u64};
use super::wire_contract::WireRecord;
use super::{MAX_SCRIPT_FIELDS_PER_SNAPSHOT, MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES, MAX_SCRIPT_SNAPSHOT_BYTES};
use crate::core::net_serializable::{NetReader, NetWriter};

/// Fields to a byte of the presence mask.
const MASK_BITS: usize = u8::BITS as usize;
/// Room for the entity, the type, a short mask and a few lengths.
const ENCODED_KEY_CAPACITY: usize = 16;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptFieldRecord {
    pub(super) field_id: NonZeroU32,
    pub(super) storage: ScriptFieldStorage,
    pub(super) policy: acacia_script_fields::ReplicationPolicy,
    pub(super) bytes: Vec<u8>,
}

impl ScriptFieldRecord {
    pub fn try_new(
        field_id: u32,
        storage: ScriptFieldStorage,
        policy: acacia_script_fields::ReplicationPolicy,
        bytes: Vec<u8>,
    ) -> Result<Self, ScriptReplicationError> {
        let field_id = validate_field(field_id, storage, policy, &bytes)?;
        Ok(Self {
            field_id,
            storage,
            policy,
            bytes,
        })
    }

    pub const fn field_id(&self) -> NonZeroU32 {
        self.field_id
    }

    pub const fn storage(&self) -> ScriptFieldStorage {
        self.storage
    }

    pub const fn policy(&self) -> acacia_script_fields::ReplicationPolicy {
        self.policy
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Checks what every field on the wire keeps to, whatever its schema says.
pub(super) fn validate_field(
    field_id: u32,
    storage: ScriptFieldStorage,
    policy: acacia_script_fields::ReplicationPolicy,
    bytes: &[u8],
) -> Result<NonZeroU32, ScriptReplicationError> {
    if !policy.replicated {
        return Err(ScriptReplicationError::InvalidReplicationPolicy {
            bits: policy.wire_bits(),
        });
    }
    let field_id = NonZeroU32::new(field_id).ok_or(ScriptReplicationError::ZeroIdentity {
        field: "script field ID",
    })?;
    let maximum = match storage {
        ScriptFieldStorage::Fixed => MAX_FIXED_BLOB_BYTES,
        ScriptFieldStorage::Dynamic => MAX_DYNAMIC_FIELD_BYTES,
    };
    if bytes.len() > maximum {
        return Err(ScriptReplicationError::FieldBytesLimit {
            field_id,
            actual: bytes.len(),
            maximum,
        });
    }
    Ok(field_id)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptReferenceAttachment {
    bytes: Vec<u8>,
}

impl ScriptReferenceAttachment {
    pub fn try_new(bytes: Vec<u8>) -> Result<Self, ScriptReplicationError> {
        if bytes.is_empty() {
            return Err(ScriptReplicationError::EmptyReferenceAttachment);
        }
        if bytes.len() > MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES {
            return Err(ScriptReplicationError::ReferenceAttachmentLimit { actual: bytes.len() });
        }
        Ok(Self { bytes })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptSnapshot {
    pub(super) entity: NetworkEntityId,
    pub(super) script_type_id: NonZeroU64,
    pub(super) layout_id: NonZeroU64,
    pub(super) network_schema_id: NonZeroU64,
    pub(super) fields: Vec<ScriptFieldRecord>,
    pub(super) reference_attachment: Option<ScriptReferenceAttachment>,
}

impl ScriptSnapshot {
    pub fn try_new(
        entity: NetworkEntityId,
        script_type_id: u64,
        layout_id: u64,
        network_schema_id: u64,
        fields: Vec<ScriptFieldRecord>,
        reference_attachment: Option<ScriptReferenceAttachment>,
    ) -> Result<Self, ScriptReplicationError> {
        validate_field_count(fields.len())?;
        validate_field_order(&fields)?;
        let snapshot = Self {
            entity,
            script_type_id: nonzero_u64(script_type_id, "script type ID")?,
            layout_id: nonzero_u64(layout_id, "script layout ID")?,
            network_schema_id: nonzero_u64(network_schema_id, "script network schema ID")?,
            fields,
            reference_attachment,
        };
        snapshot.payload_len()?;
        Ok(snapshot)
    }

    pub const fn entity(&self) -> NetworkEntityId {
        self.entity
    }

    pub const fn script_type_id(&self) -> u64 {
        self.script_type_id.get()
    }

    pub const fn layout_id(&self) -> u64 {
        self.layout_id.get()
    }

    pub const fn network_schema_id(&self) -> u64 {
        self.network_schema_id.get()
    }

    pub fn fields(&self) -> &[ScriptFieldRecord] {
        &self.fields
    }

    pub const fn reference_attachment(&self) -> Option<&ScriptReferenceAttachment> {
        self.reference_attachment.as_ref()
    }

    /// The field of local id `field_id`, when the snapshot holds it.
    pub(super) fn field(&self, field_id: NonZeroU32) -> Option<&ScriptFieldRecord> {
        self.fields
            .binary_search_by_key(&field_id, ScriptFieldRecord::field_id)
            .ok()
            .map(|index| &self.fields[index])
    }

    /// The bytes of the fields and the attachment, within what a script may take.
    fn payload_len(&self) -> Result<usize, ScriptReplicationError> {
        payload_len(
            self.fields.iter().map(ScriptFieldRecord::bytes),
            self.reference_attachment.as_ref(),
        )
    }
}

fn validate_field_count(actual: usize) -> Result<(), ScriptReplicationError> {
    if actual > MAX_SCRIPT_FIELDS_PER_SNAPSHOT {
        return Err(ScriptReplicationError::FieldCountLimit { actual });
    }
    Ok(())
}

fn payload_len<'a>(
    fields: impl Iterator<Item = &'a [u8]>,
    attachment: Option<&'a ScriptReferenceAttachment>,
) -> Result<usize, ScriptReplicationError> {
    let total = fields
        .chain(attachment.map(ScriptReferenceAttachment::bytes))
        .fold(0usize, |total, bytes| total.saturating_add(bytes.len()));
    if total > MAX_SCRIPT_SNAPSHOT_BYTES {
        return Err(ScriptReplicationError::SnapshotBytesLimit { actual: total });
    }
    Ok(total)
}

pub(super) fn validate_field_order(fields: &[ScriptFieldRecord]) -> Result<(), ScriptReplicationError> {
    for pair in fields.windows(2) {
        if pair[0].field_id == pair[1].field_id {
            return Err(ScriptReplicationError::DuplicateField {
                field_id: pair[0].field_id,
            });
        }
        if pair[0].field_id > pair[1].field_id {
            return Err(ScriptReplicationError::NonCanonicalFieldOrder {
                previous: pair[0].field_id,
                current: pair[1].field_id,
            });
        }
    }
    Ok(())
}

/// Encodes `snapshot` for a batch. It names its type by position in the agreed
/// schema and marks the fields it holds in a bit mask, in the order of that
/// type's row, so only a catalog of the same schema can read the bytes.
pub fn encode_script_snapshot(
    catalog: &ScriptReplicationCatalog,
    snapshot: &ScriptSnapshot,
) -> Result<Vec<u8>, ScriptReplicationError> {
    EncodedScript::encode(catalog, snapshot).map(|encoded| encoded.bytes)
}

/// An encoded snapshot and where its parts are, so that the snapshot of some of
/// its fields is cut from it. Fields go by their position in the type's row.
pub(crate) struct EncodedScript {
    bytes: Vec<u8>,
    /// Where the key ends and the presence mask starts.
    mask_start: usize,
    /// Where each field ends. One that the snapshot lacks takes no bytes.
    field_ends: Vec<usize>,
}

impl EncodedScript {
    pub(crate) fn encode(
        catalog: &ScriptReplicationCatalog,
        snapshot: &ScriptSnapshot,
    ) -> Result<Self, ScriptReplicationError> {
        matching_schema(catalog, snapshot)?;
        Self::write(
            &catalog.wire.records[&snapshot.script_type_id()],
            snapshot.entity,
            snapshot.payload_len()?,
            |field_id| {
                let field = snapshot.field(field_id)?;
                Some((field.storage, field.bytes()))
            },
            snapshot.reference_attachment.as_ref(),
        )
    }

    /// Encodes every replicated field of a script of `schema` straight from its
    /// storage. `fields` and `attachment` are what
    /// [`collect_fields`](super::apply::collect_fields) checked.
    pub(super) fn encode_fields(
        catalog: &ScriptReplicationCatalog,
        schema: &ScriptRecordSchema,
        entity: NetworkEntityId,
        fields: &[&[u8]],
        attachment: Option<&ScriptReferenceAttachment>,
    ) -> Result<Self, ScriptReplicationError> {
        validate_field_count(fields.len())?;
        Self::write(
            &catalog.wire.records[&schema.script_type_id.get()],
            entity,
            payload_len(fields.iter().copied(), attachment)?,
            |field_id| {
                let index = schema
                    .fields
                    .binary_search_by_key(&field_id, ScriptFieldSchema::field_id)
                    .ok()?;
                Some((schema.fields[index].storage, fields[index]))
            },
            attachment,
        )
    }

    fn write<'a>(
        contract: &WireRecord,
        entity: NetworkEntityId,
        payload_len: usize,
        field: impl Fn(NonZeroU32) -> Option<(ScriptFieldStorage, &'a [u8])>,
        attachment: Option<&ScriptReferenceAttachment>,
    ) -> Result<Self, ScriptReplicationError> {
        let mut bytes = Vec::with_capacity(payload_len + ENCODED_KEY_CAPACITY);
        let mut writer = NetWriter::new(&mut bytes);
        writer.write_u64(entity.value());
        writer.write_u64(contract.position);
        let mask_start = bytes.len();
        write_mask(&mut bytes, contract.fields.len(), |position| {
            field(contract.fields[position]).is_some()
        });
        let mut field_ends = Vec::with_capacity(contract.fields.len());
        for field_id in &contract.fields {
            if let Some((storage, field_bytes)) = field(*field_id) {
                let mut writer = NetWriter::new(&mut bytes);
                match storage {
                    ScriptFieldStorage::Fixed => writer.write_raw(field_bytes),
                    ScriptFieldStorage::Dynamic => writer.write_bytes(field_bytes),
                }
            }
            field_ends.push(bytes.len());
        }
        if let Some(attachment) = attachment {
            NetWriter::new(&mut bytes).write_bytes(&attachment.bytes);
        }
        if bytes.len() > MAX_SCRIPT_SNAPSHOT_BYTES {
            return Err(ScriptReplicationError::SnapshotBytesLimit { actual: bytes.len() });
        }
        Ok(Self {
            bytes,
            mask_start,
            field_ends,
        })
    }

    /// The whole snapshot.
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn field_count(&self) -> usize {
        self.field_ends.len()
    }

    pub(crate) fn field(&self, position: usize) -> &[u8] {
        let start = match position.checked_sub(1) {
            Some(previous) => self.field_ends[previous],
            None => self.mask_start + mask_len(self.field_ends.len()),
        };
        &self.bytes[start..self.field_ends[position]]
    }

    /// The reference attachment with its length, or nothing.
    pub(crate) fn attachment(&self) -> &[u8] {
        self.field_ends.last().map_or(&[], |end| &self.bytes[*end..])
    }

    /// The encoded snapshot of the fields that `is_kept` names, and of the
    /// attachment when they are the ones that need it.
    pub(crate) fn cut(&self, is_kept: impl Fn(usize) -> bool, with_attachment: bool) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.bytes.len());
        bytes.extend_from_slice(&self.bytes[..self.mask_start]);
        write_mask(&mut bytes, self.field_count(), &is_kept);
        for position in (0..self.field_count()).filter(|position| is_kept(*position)) {
            bytes.extend_from_slice(self.field(position));
        }
        if with_attachment {
            bytes.extend_from_slice(self.attachment());
        }
        bytes
    }
}

/// The bytes of a presence mask over `fields` fields.
const fn mask_len(fields: usize) -> usize {
    fields.div_ceil(MASK_BITS)
}

fn write_mask(output: &mut Vec<u8>, fields: usize, is_present: impl Fn(usize) -> bool) {
    let start = output.len();
    output.resize(start + mask_len(fields), 0);
    for position in (0..fields).filter(|position| is_present(*position)) {
        output[start + position / MASK_BITS] |= 1 << (position % MASK_BITS);
    }
}

/// Decodes the bytes [`encode_script_snapshot`] wrote, in local identities. The
/// snapshot holds the fields that its sender marked, which can be some of them.
pub fn decode_script_snapshot(
    catalog: &ScriptReplicationCatalog,
    bytes: &[u8],
) -> Result<ScriptSnapshot, ScriptReplicationError> {
    if bytes.len() > MAX_SCRIPT_SNAPSHOT_BYTES {
        return Err(ScriptReplicationError::SnapshotBytesLimit { actual: bytes.len() });
    }
    let mut reader = SnapshotReader::new(bytes);
    let (entity, position) = reader.read_key()?;
    let local_type = catalog.wire.local_type_at(position)?;
    let schema = &catalog.records[&local_type];
    let contract = &catalog.wire.records[&local_type];

    let mask = reader.take(mask_len(contract.fields.len()))?;
    let is_present = |position: usize| mask[position / MASK_BITS] >> (position % MASK_BITS) & 1 != 0;
    if let Some(position) = (contract.fields.len()..mask.len() * MASK_BITS).find(|position| is_present(*position)) {
        return Err(ScriptReplicationError::UnknownFieldPosition { position });
    }

    let mut fields = Vec::with_capacity(contract.fields.len());
    let mut holds_references = false;
    let marked = catalog
        .row_fields(local_type)
        .enumerate()
        .filter(|(position, _)| is_present(*position));
    for (_, field) in marked {
        let field_id = field.field_id;
        holds_references |= field.contains_reference_ordinals;
        let field_bytes = match field.fixed_size {
            Some(size) => reader.take(size)?,
            None => reader.read_sized(MAX_DYNAMIC_FIELD_BYTES, |actual| {
                ScriptReplicationError::FieldBytesLimit {
                    field_id,
                    actual,
                    maximum: MAX_DYNAMIC_FIELD_BYTES,
                }
            })?,
        };
        fields.push(ScriptFieldRecord {
            field_id,
            storage: field.storage,
            policy: field.policy,
            bytes: field_bytes.to_vec(),
        });
    }
    fields.sort_unstable_by_key(ScriptFieldRecord::field_id);
    let reference_attachment = if holds_references {
        let attachment = reader.read_sized(MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES, |actual| {
            ScriptReplicationError::ReferenceAttachmentLimit { actual }
        })?;
        Some(ScriptReferenceAttachment::try_new(attachment.to_vec())?)
    } else {
        None
    };
    if reader.remaining() != 0 {
        return Err(ScriptReplicationError::TrailingSnapshotBytes {
            count: reader.remaining(),
        });
    }
    ScriptSnapshot::try_new(
        entity,
        local_type,
        schema.layout_id.get(),
        schema.network_schema_id.get(),
        fields,
        reference_attachment,
    )
}

/// The entity of an encoded snapshot and the position of its type in the
/// agreed schema, which order the scripts of a batch.
pub(super) fn read_script_key(bytes: &[u8]) -> Result<(NetworkEntityId, u64), ScriptReplicationError> {
    SnapshotReader::new(bytes).read_key()
}

/// Reads a script with the crate's wire helpers and names each failure.
struct SnapshotReader<'a> {
    reader: NetReader<'a>,
    length: usize,
}

impl<'a> SnapshotReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            reader: NetReader::new(bytes),
            length: bytes.len(),
        }
    }

    fn remaining(&self) -> usize {
        self.reader.remaining()
    }

    fn read_key(&mut self) -> Result<(NetworkEntityId, u64), ScriptReplicationError> {
        let entity = NetworkEntityId::new(self.read_varint()?).ok_or(ScriptReplicationError::ZeroIdentity {
            field: "network entity ID",
        })?;
        Ok((entity, self.read_varint()?))
    }

    fn read_varint(&mut self) -> Result<u64, ScriptReplicationError> {
        let offset = self.length - self.remaining();
        self.reader.read_u64().map_err(|_| {
            if self.reader.truncated {
                ScriptReplicationError::TruncatedSnapshot {
                    offset: self.length,
                    needed: 1,
                }
            } else {
                ScriptReplicationError::InvalidSnapshotVarint { offset }
            }
        })
    }

    /// The bytes behind a varint length, once the length is within `maximum`.
    fn read_sized(
        &mut self,
        maximum: usize,
        limit: impl FnOnce(usize) -> ScriptReplicationError,
    ) -> Result<&'a [u8], ScriptReplicationError> {
        let length = usize::try_from(self.read_varint()?).unwrap_or(usize::MAX);
        if length > maximum {
            return Err(limit(length));
        }
        self.take(length)
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], ScriptReplicationError> {
        let offset = self.length - self.remaining();
        self.reader
            .take(count)
            .map_err(|_| ScriptReplicationError::TruncatedSnapshot { offset, needed: count })
    }
}

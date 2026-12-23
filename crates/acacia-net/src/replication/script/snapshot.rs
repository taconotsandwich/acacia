use std::num::{NonZeroU32, NonZeroU64};

use acacia_scripting_core::script_packet::{MAX_DYNAMIC_FIELD_BYTES, MAX_FIXED_BLOB_BYTES};

use super::super::entity::NetworkEntityId;
use super::apply::matching_schema;
use super::catalog::{ScriptFieldStorage, ScriptReplicationCatalog};
use super::error::{ScriptReplicationError, nonzero_u64};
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
        if fields.len() > MAX_SCRIPT_FIELDS_PER_SNAPSHOT {
            return Err(ScriptReplicationError::FieldCountLimit { actual: fields.len() });
        }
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
        let attachment = self.reference_attachment.as_ref().map(ScriptReferenceAttachment::bytes);
        let total = self
            .fields
            .iter()
            .map(ScriptFieldRecord::bytes)
            .chain(attachment)
            .fold(0usize, |total, bytes| total.saturating_add(bytes.len()));
        if total > MAX_SCRIPT_SNAPSHOT_BYTES {
            return Err(ScriptReplicationError::SnapshotBytesLimit { actual: total });
        }
        Ok(total)
    }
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
    matching_schema(catalog, snapshot)?;
    let contract = &catalog.wire.records[&snapshot.script_type_id()];
    let mut output = Vec::with_capacity(snapshot.payload_len()? + ENCODED_KEY_CAPACITY);
    let mut writer = NetWriter::new(&mut output);
    writer.write_u64(snapshot.entity.value());
    writer.write_u64(contract.position);
    for fields in contract.fields.chunks(MASK_BITS) {
        let mask = fields.iter().enumerate().fold(0, |mask, (bit, field_id)| {
            mask | u8::from(snapshot.field(*field_id).is_some()) << bit
        });
        writer.write_u8(mask);
    }
    for field in contract.fields.iter().filter_map(|field_id| snapshot.field(*field_id)) {
        match field.storage {
            ScriptFieldStorage::Fixed => writer.write_raw(&field.bytes),
            ScriptFieldStorage::Dynamic => writer.write_bytes(&field.bytes),
        }
    }
    if let Some(attachment) = &snapshot.reference_attachment {
        writer.write_bytes(&attachment.bytes);
    }
    if output.len() > MAX_SCRIPT_SNAPSHOT_BYTES {
        return Err(ScriptReplicationError::SnapshotBytesLimit { actual: output.len() });
    }
    Ok(output)
}

/// Decodes the bytes [`encode_script_snapshot`] wrote, in local identities.
/// Every replicated field of the type must be present.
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

    let mask = reader.take(contract.fields.len().div_ceil(MASK_BITS))?;
    let is_present = |position: usize| mask[position / MASK_BITS] >> (position % MASK_BITS) & 1 != 0;
    if let Some(position) = (contract.fields.len()..mask.len() * MASK_BITS).find(|position| is_present(*position)) {
        return Err(ScriptReplicationError::UnknownFieldPosition { position });
    }
    if let Some(position) = (0..contract.fields.len()).find(|position| !is_present(*position)) {
        return Err(ScriptReplicationError::MissingField {
            field_id: contract.fields[position],
        });
    }

    let mut fields = Vec::with_capacity(contract.fields.len());
    for &field_id in &contract.fields {
        let field = schema
            .field(field_id)
            .expect("a contract names the fields of its schema");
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
    let reference_attachment = if schema.has_references() {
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

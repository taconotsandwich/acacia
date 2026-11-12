use std::num::{NonZeroU32, NonZeroU64};

use acacia_scripting_core::script_packet::{MAX_DYNAMIC_FIELD_BYTES, MAX_FIXED_BLOB_BYTES};

use super::super::entity::NetworkEntityId;
use super::catalog::ScriptFieldStorage;
use super::error::{ScriptReplicationError, nonzero_u64};
use super::{
    MAX_SCRIPT_FIELDS_PER_SNAPSHOT, MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES,
    MAX_SCRIPT_SNAPSHOT_BYTES,
};

const SCRIPT_SNAPSHOT_MAGIC: [u8; 4] = *b"ACSR";
pub(super) const SCRIPT_SNAPSHOT_V1: u16 = 1;
const SCRIPT_SNAPSHOT_FLAG_REFERENCE_ATTACHMENT: u16 = 1;
const SCRIPT_SNAPSHOT_HEADER_BYTES: usize = 48;
const SCRIPT_FIELD_HEADER_BYTES: usize = 12;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptFieldRecord {
    pub(super) field_id: NonZeroU32,
    pub(super) storage: ScriptFieldStorage,
    pub(super) policy: acacia_scripting_core::ReplicationPolicy,
    pub(super) bytes: Vec<u8>,
}

impl ScriptFieldRecord {
    pub fn try_new(
        field_id: u32,
        storage: ScriptFieldStorage,
        policy: acacia_scripting_core::ReplicationPolicy,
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

    pub const fn policy(&self) -> acacia_scripting_core::ReplicationPolicy {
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
            return Err(ScriptReplicationError::ReferenceAttachmentLimit {
                actual: bytes.len(),
            });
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
            return Err(ScriptReplicationError::FieldCountLimit {
                actual: fields.len(),
            });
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
        snapshot.encoded_len()?;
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

    fn encoded_len(&self) -> Result<usize, ScriptReplicationError> {
        let fields_len = self.fields.iter().try_fold(0usize, |total, field| {
            total
                .checked_add(SCRIPT_FIELD_HEADER_BYTES)
                .and_then(|total| total.checked_add(field.bytes.len()))
                .ok_or(ScriptReplicationError::SnapshotBytesLimit { actual: usize::MAX })
        })?;
        let reference_len = self
            .reference_attachment
            .as_ref()
            .map_or(0, |attachment| attachment.bytes.len());
        let total = SCRIPT_SNAPSHOT_HEADER_BYTES
            .checked_add(fields_len)
            .and_then(|total| total.checked_add(reference_len))
            .ok_or(ScriptReplicationError::SnapshotBytesLimit { actual: usize::MAX })?;
        if total > MAX_SCRIPT_SNAPSHOT_BYTES {
            return Err(ScriptReplicationError::SnapshotBytesLimit { actual: total });
        }
        Ok(total)
    }
}

pub(super) fn validate_field_order(
    fields: &[ScriptFieldRecord],
) -> Result<(), ScriptReplicationError> {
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

pub fn encode_script_snapshot(
    snapshot: &ScriptSnapshot,
) -> Result<Vec<u8>, ScriptReplicationError> {
    let encoded_len = snapshot.encoded_len()?;
    let mut output = Vec::with_capacity(encoded_len);
    output.extend_from_slice(&SCRIPT_SNAPSHOT_MAGIC);
    output.extend_from_slice(&SCRIPT_SNAPSHOT_V1.to_le_bytes());
    let flags = if snapshot.reference_attachment.is_some() {
        SCRIPT_SNAPSHOT_FLAG_REFERENCE_ATTACHMENT
    } else {
        0
    };
    output.extend_from_slice(&flags.to_le_bytes());
    output.extend_from_slice(&snapshot.entity.get().to_le_bytes());
    output.extend_from_slice(&snapshot.script_type_id.get().to_le_bytes());
    output.extend_from_slice(&snapshot.layout_id.get().to_le_bytes());
    output.extend_from_slice(&snapshot.network_schema_id.get().to_le_bytes());
    output.extend_from_slice(&(snapshot.fields.len() as u32).to_le_bytes());
    let attachment_len = snapshot
        .reference_attachment
        .as_ref()
        .map_or(0, |attachment| attachment.bytes.len());
    output.extend_from_slice(&(attachment_len as u32).to_le_bytes());
    for field in &snapshot.fields {
        output.extend_from_slice(&field.field_id.get().to_le_bytes());
        output.push(field.storage as u8);
        output.push(field.policy.wire_bits());
        output.extend_from_slice(&0u16.to_le_bytes());
        output.extend_from_slice(&(field.bytes.len() as u32).to_le_bytes());
        output.extend_from_slice(&field.bytes);
    }
    if let Some(attachment) = &snapshot.reference_attachment {
        output.extend_from_slice(&attachment.bytes);
    }
    debug_assert_eq!(output.len(), encoded_len);
    Ok(output)
}

pub fn decode_script_snapshot(bytes: &[u8]) -> Result<ScriptSnapshot, ScriptReplicationError> {
    if bytes.len() > MAX_SCRIPT_SNAPSHOT_BYTES {
        return Err(ScriptReplicationError::SnapshotBytesLimit {
            actual: bytes.len(),
        });
    }
    let mut reader = SnapshotReader::new(bytes);
    if reader.take(4)? != SCRIPT_SNAPSHOT_MAGIC {
        return Err(ScriptReplicationError::InvalidSnapshotMagic);
    }
    let version = reader.read_u16()?;
    if version != SCRIPT_SNAPSHOT_V1 {
        return Err(ScriptReplicationError::UnsupportedSnapshotVersion { version });
    }
    let flags = reader.read_u16()?;
    if flags & !SCRIPT_SNAPSHOT_FLAG_REFERENCE_ATTACHMENT != 0 {
        return Err(ScriptReplicationError::ReservedSnapshotFlags { flags });
    }
    let entity =
        NetworkEntityId::new(reader.read_u64()?).ok_or(ScriptReplicationError::ZeroIdentity {
            field: "network entity ID",
        })?;
    let script_type_id = reader.read_u64()?;
    let layout_id = reader.read_u64()?;
    let network_schema_id = reader.read_u64()?;
    let field_count = reader.read_u32()? as usize;
    if field_count > MAX_SCRIPT_FIELDS_PER_SNAPSHOT {
        return Err(ScriptReplicationError::FieldCountLimit {
            actual: field_count,
        });
    }
    let attachment_len = reader.read_u32()? as usize;
    if attachment_len > MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES {
        return Err(ScriptReplicationError::ReferenceAttachmentLimit {
            actual: attachment_len,
        });
    }
    let has_attachment = flags & SCRIPT_SNAPSHOT_FLAG_REFERENCE_ATTACHMENT != 0;
    if has_attachment != (attachment_len != 0) {
        return Err(ScriptReplicationError::ReferenceAttachmentFlagMismatch);
    }

    let mut fields = Vec::with_capacity(field_count);
    for _ in 0..field_count {
        let field_id = reader.read_u32()?;
        let storage_raw = reader.read_u8()?;
        let storage = ScriptFieldStorage::from_wire(storage_raw)
            .ok_or(ScriptReplicationError::InvalidFieldStorage { value: storage_raw })?;
        let policy = reader.read_u8()?;
        if !matches!(policy, 1 | 3 | 5 | 7) {
            return Err(ScriptReplicationError::InvalidReplicationPolicy { bits: policy });
        }
        let reserved = reader.read_u16()?;
        if reserved != 0 {
            return Err(ScriptReplicationError::ReservedFieldBits { bits: reserved });
        }
        let field_len = reader.read_u32()? as usize;
        let maximum = match storage {
            ScriptFieldStorage::Fixed => MAX_FIXED_BLOB_BYTES,
            ScriptFieldStorage::Dynamic => MAX_DYNAMIC_FIELD_BYTES,
        };
        if field_len > maximum {
            return Err(ScriptReplicationError::FieldBytesLimit {
                field_id: NonZeroU32::new(field_id).unwrap_or(NonZeroU32::MIN),
                actual: field_len,
                maximum,
            });
        }
        let field_bytes = reader.take(field_len)?.to_vec();
        fields.push(ScriptFieldRecord::try_new(
            field_id,
            storage,
            acacia_scripting_core::ReplicationPolicy::from_wire_bits(policy)
                .expect("validated replicated policy"),
            field_bytes,
        )?);
    }
    let reference_attachment = if has_attachment {
        Some(ScriptReferenceAttachment::try_new(
            reader.take(attachment_len)?.to_vec(),
        )?)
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
        script_type_id,
        layout_id,
        network_schema_id,
        fields,
        reference_attachment,
    )
}

struct SnapshotReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> SnapshotReader<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], ScriptReplicationError> {
        let end =
            self.offset
                .checked_add(count)
                .ok_or(ScriptReplicationError::TruncatedSnapshot {
                    offset: self.offset,
                    needed: count,
                })?;
        let value =
            self.bytes
                .get(self.offset..end)
                .ok_or(ScriptReplicationError::TruncatedSnapshot {
                    offset: self.offset,
                    needed: count,
                })?;
        self.offset = end;
        Ok(value)
    }

    fn read_u8(&mut self) -> Result<u8, ScriptReplicationError> {
        Ok(self.take(1)?[0])
    }

    fn read_u16(&mut self) -> Result<u16, ScriptReplicationError> {
        Ok(u16::from_le_bytes(
            self.take(2)?.try_into().expect("two-byte slice"),
        ))
    }

    fn read_u32(&mut self) -> Result<u32, ScriptReplicationError> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("four-byte slice"),
        ))
    }

    fn read_u64(&mut self) -> Result<u64, ScriptReplicationError> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("eight-byte slice"),
        ))
    }

    const fn remaining(&self) -> usize {
        self.bytes.len() - self.offset
    }
}

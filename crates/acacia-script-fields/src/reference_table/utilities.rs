use std::cmp::Ordering as CmpOrdering;

use crate::field_map::{DynamicReferenceRole, ReferenceFieldRole};

use super::mutation::{ReferenceMutationPatch, ReferencePayloadFingerprint};
use super::table_tail::ReferenceTableError;
use super::types::ReferencePayload;

pub(super) fn utf16_ordinal_cmp(left: &str, right: &str) -> CmpOrdering {
    left.encode_utf16().cmp(right.encode_utf16())
}

pub(super) fn reference_field_role_sort_key(role: &ReferenceFieldRole) -> (u8, &str) {
    match role {
        ReferenceFieldRole::Fixed => (0, ""),
        ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Element,
            aggregate_path,
        } => (1, aggregate_path.as_deref().unwrap_or("")),
        ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Value,
            aggregate_path,
        } => (2, aggregate_path.as_deref().unwrap_or("")),
    }
}

pub(super) fn validate_mutation_patch_order(patches: &[ReferenceMutationPatch]) -> Result<(), ReferenceTableError> {
    if patches.is_empty() {
        return Err(ReferenceTableError::EmptyMutationPatches);
    }
    for pair in patches.windows(2) {
        match utf16_ordinal_cmp(&pair[0].field_name, &pair[1].field_name) {
            CmpOrdering::Less => {}
            CmpOrdering::Equal => {
                return Err(ReferenceTableError::DuplicateMutationField(pair[0].field_name.clone()));
            }
            CmpOrdering::Greater => {
                return Err(ReferenceTableError::MutationPatchesOutOfOrder {
                    previous: pair[0].field_name.clone(),
                    next: pair[1].field_name.clone(),
                });
            }
        }
    }
    Ok(())
}

pub(super) fn payload_fingerprint(payload: &ReferencePayload) -> ReferencePayloadFingerprint {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"acacia-reference-owner-payload");
    bytes.extend_from_slice(&(payload.fixed.len() as u64).to_le_bytes());
    bytes.extend_from_slice(&payload.fixed);
    let mut dynamic = payload.dynamic.iter().collect::<Vec<_>>();
    dynamic.sort_by(|left, right| utf16_ordinal_cmp(left.0, right.0));
    bytes.extend_from_slice(&(dynamic.len() as u64).to_le_bytes());
    for (name, value) in dynamic {
        bytes.extend_from_slice(&(name.len() as u64).to_le_bytes());
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(&(value.len() as u64).to_le_bytes());
        bytes.extend_from_slice(value);
    }
    ReferencePayloadFingerprint {
        low: xxhash_rust::xxh64::xxh64(&bytes, 0x7e3d_1ac4_9912_065b),
        high: xxhash_rust::xxh64::xxh64(&bytes, 0xc93a_ba29_73f6_40dd),
    }
}

pub(super) struct ReferenceByteCursor<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> ReferenceByteCursor<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    pub(super) fn position(&self) -> usize {
        self.position
    }

    pub(super) fn len(&self) -> usize {
        self.bytes.len()
    }

    pub(super) fn at_end(&self) -> bool {
        self.position == self.bytes.len()
    }

    pub(super) fn read_i32(&mut self) -> Result<i32, ReferenceTableError> {
        let bytes = self.take::<4>()?;
        Ok(i32::from_le_bytes(bytes))
    }

    pub(super) fn read_nonnegative_i32(&mut self) -> Result<usize, ReferenceTableError> {
        let value = self.read_i32()?;
        usize::try_from(value).map_err(|_| ReferenceTableError::MalformedReferencePayload)
    }

    pub(super) fn read_collection_count(&mut self) -> Result<Option<u32>, ReferenceTableError> {
        let count = self.read_i32()?;
        if count == -1 {
            return Ok(None);
        }
        u32::try_from(count)
            .map(Some)
            .map_err(|_| ReferenceTableError::MalformedReferencePayload)
    }

    pub(super) fn read_u64(&mut self) -> Result<u64, ReferenceTableError> {
        let bytes = self.take::<8>()?;
        Ok(u64::from_le_bytes(bytes))
    }

    pub(super) fn skip(&mut self, count: usize) -> Result<(), ReferenceTableError> {
        let end = self
            .position
            .checked_add(count)
            .ok_or(ReferenceTableError::MalformedReferencePayload)?;
        if end > self.bytes.len() {
            return Err(ReferenceTableError::MalformedReferencePayload);
        }
        self.position = end;
        Ok(())
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], ReferenceTableError> {
        let end = self
            .position
            .checked_add(N)
            .ok_or(ReferenceTableError::MalformedReferencePayload)?;
        let bytes = self
            .bytes
            .get(self.position..end)
            .ok_or(ReferenceTableError::MalformedReferencePayload)?;
        self.position = end;
        bytes
            .try_into()
            .map_err(|_| ReferenceTableError::MalformedReferencePayload)
    }
}

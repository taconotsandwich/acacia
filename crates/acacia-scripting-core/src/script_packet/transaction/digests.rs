use std::collections::BTreeSet;

use acacia_script_fields::reference_table::{
    mutation::AdoptedReference,
    types::{CollectedReference, ReferenceOwnerId, ReferencePayload},
};

use super::error::PreparedTransactionError;
use super::{
    DIGEST_NONZERO_FALLBACK, PlanDigest, PreparedAdoption, PreparedCommitHandle, PreparedRetirement, RetirementReason,
};

pub(super) fn map_adoptions(
    owner: ReferenceOwnerId,
    adopted: &[AdoptedReference],
) -> Result<Vec<PreparedAdoption>, PreparedTransactionError> {
    let mut result = adopted
        .iter()
        .map(|entry| {
            let local_id = u32::try_from(entry.local_id())
                .map_err(|_| PreparedTransactionError::LocalIdOutOfRange(entry.local_id()))?;
            if local_id == 0 {
                return Err(PreparedTransactionError::LocalIdOutOfRange(entry.local_id()));
            }
            Ok(PreparedAdoption {
                local_id,
                table_owner_id: owner.value(),
                reference_id: entry.id().value(),
                concrete_type_id: entry.concrete_type_id(),
                layout_id: entry.layout_id().value(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    result.sort_by_key(|entry| entry.local_id);
    if result.windows(2).any(|pair| pair[0].local_id == pair[1].local_id) {
        return Err(PreparedTransactionError::DuplicateLocalId);
    }
    Ok(result)
}

pub(super) fn map_retirements(
    owner: ReferenceOwnerId,
    collected: &[CollectedReference],
    reason: RetirementReason,
) -> Vec<PreparedRetirement> {
    let mut retirements = collected
        .iter()
        .filter(|entry| entry.entry().gc_handle().0 != 0)
        .map(|entry| PreparedRetirement {
            table_owner_id: owner.value(),
            reference_id: entry.id().value(),
            concrete_type_id: entry.entry().concrete_type_id(),
            layout_id: entry.entry().layout_id().value(),
            gc_handle: entry.entry().gc_handle().0,
            reason,
        })
        .collect::<Vec<_>>();
    retirements.sort_by_key(|entry| (entry.table_owner_id, entry.reference_id));
    retirements
}

pub(super) fn validate_commit_handles(
    adoptions: &[PreparedAdoption],
    forbidden_handles: &BTreeSet<u64>,
    handles: &[PreparedCommitHandle],
) -> Result<(), PreparedTransactionError> {
    if handles.len() != adoptions.len() {
        return Err(PreparedTransactionError::HandleCountMismatch {
            expected: adoptions.len(),
            actual: handles.len(),
        });
    }
    let mut unique = BTreeSet::new();
    for (adoption, handle) in adoptions.iter().zip(handles) {
        if handle.local_id != adoption.local_id
            || handle.table_owner_id != adoption.table_owner_id
            || handle.reference_id != adoption.reference_id
            || handle.concrete_type_id != adoption.concrete_type_id
            || handle.layout_id != adoption.layout_id
        {
            return Err(PreparedTransactionError::AdoptionIdentityMismatch {
                local_id: handle.local_id,
            });
        }
        if handle.gc_handle == 0 || forbidden_handles.contains(&handle.gc_handle) || !unique.insert(handle.gc_handle) {
            return Err(PreparedTransactionError::InvalidAdoptionHandle {
                local_id: handle.local_id,
                handle: handle.gc_handle,
            });
        }
    }
    Ok(())
}

pub(super) fn digest_plan(
    table_owner: ReferenceOwnerId,
    adoptions: &[PreparedAdoption],
    retirements: &[PreparedRetirement],
    payload: &ReferencePayload,
) -> Result<PlanDigest, PreparedTransactionError> {
    let bytes = encode_plan_bytes(table_owner, adoptions, retirements, payload)?;
    Ok(hash128(&bytes))
}

pub(super) fn encode_plan_bytes(
    table_owner: ReferenceOwnerId,
    adoptions: &[PreparedAdoption],
    retirements: &[PreparedRetirement],
    payload: &ReferencePayload,
) -> Result<Vec<u8>, PreparedTransactionError> {
    let mut bytes = CanonicalDigestBytes::new(b"acacia-script-plan\0");
    bytes.write_u64(table_owner.value());
    bytes.write_payload(payload)?;

    bytes.write_len(adoptions.len())?;
    for adoption in adoptions {
        bytes.write_adoption(adoption);
    }

    bytes.write_len(retirements.len())?;
    for retirement in retirements {
        bytes.write_retirement(retirement);
    }
    Ok(bytes.finish())
}

pub(super) fn digest_retirements(
    plan_digest: PlanDigest,
    retirements: &[PreparedRetirement],
) -> Result<PlanDigest, PreparedTransactionError> {
    let bytes = encode_retirement_ack_bytes(plan_digest, retirements)?;
    Ok(hash128(&bytes))
}

pub(super) fn encode_retirement_ack_bytes(
    plan_digest: PlanDigest,
    retirements: &[PreparedRetirement],
) -> Result<Vec<u8>, PreparedTransactionError> {
    let mut bytes = CanonicalDigestBytes::new(b"acacia-script-retirement-ack\0");
    bytes.write_u64(plan_digest.low());
    bytes.write_u64(plan_digest.high());
    bytes.write_len(retirements.len())?;
    for retirement in retirements {
        bytes.write_retirement(retirement);
    }
    Ok(bytes.finish())
}

pub fn terminal_digest(
    plan_digest: PlanDigest,
    owner_revision: u64,
    fixed_revision: u64,
    graph_revision: u64,
    table_owner_id: u64,
    adopted_count: u32,
    retired_count: u32,
) -> u64 {
    let mut bytes = CanonicalDigestBytes::new(b"acacia-script-terminal\0");
    bytes.write_u64(plan_digest.low());
    bytes.write_u64(plan_digest.high());
    bytes.write_u64(owner_revision);
    bytes.write_u64(fixed_revision);
    bytes.write_u64(graph_revision);
    bytes.write_u64(table_owner_id);
    bytes.write_u32(adopted_count);
    bytes.write_u32(retired_count);
    let digest = hash128(&bytes.finish());
    let folded = digest.low() ^ digest.high().rotate_left(1);
    if folded == 0 { DIGEST_NONZERO_FALLBACK } else { folded }
}

pub(super) fn hash128(bytes: &[u8]) -> PlanDigest {
    let hash = xxhash_rust::xxh3::xxh3_128(bytes);
    PlanDigest::new(hash as u64, (hash >> 64) as u64)
}

pub(super) struct CanonicalDigestBytes {
    bytes: Vec<u8>,
}

impl CanonicalDigestBytes {
    pub(super) fn new(domain: &[u8]) -> Self {
        Self { bytes: domain.to_vec() }
    }

    fn write_u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn write_u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn write_len(&mut self, length: usize) -> Result<(), PreparedTransactionError> {
        self.write_u32(u32::try_from(length).map_err(|_| PreparedTransactionError::DigestLengthOutOfRange(length))?);
        Ok(())
    }

    fn write_bytes(&mut self, value: &[u8]) -> Result<(), PreparedTransactionError> {
        self.write_len(value.len())?;
        self.bytes.extend_from_slice(value);
        Ok(())
    }

    pub(super) fn write_payload(&mut self, payload: &ReferencePayload) -> Result<(), PreparedTransactionError> {
        self.write_bytes(payload.fixed())?;
        self.write_len(payload.dynamic().len())?;
        for (name, value) in payload.dynamic() {
            self.write_bytes(name.as_bytes())?;
            self.write_bytes(value)?;
        }
        Ok(())
    }

    fn write_adoption(&mut self, adoption: &PreparedAdoption) {
        self.write_u32(adoption.local_id);
        self.write_u64(adoption.table_owner_id);
        self.write_u64(adoption.reference_id);
        self.write_u64(adoption.concrete_type_id);
        self.write_u64(adoption.layout_id);
    }

    fn write_retirement(&mut self, retirement: &PreparedRetirement) {
        self.write_u64(retirement.table_owner_id);
        self.write_u64(retirement.reference_id);
        self.write_u64(retirement.concrete_type_id);
        self.write_u64(retirement.layout_id);
        self.write_u64(retirement.gc_handle);
        self.write_u32(retirement.reason as u32);
    }

    pub(super) fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

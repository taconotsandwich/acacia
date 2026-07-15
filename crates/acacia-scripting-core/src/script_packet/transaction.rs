use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_core::Entity;
use thiserror::Error;

use crate::field_map::SerializedTypeOwnerKind;
use crate::reference_table::{
    AdoptedReference, CollectedReference, DetachedReferenceNode, ReferenceId,
    ReferenceMutationPatch, ReferenceMutationSource, ReferenceOwnerId, ReferencePayload,
    ReferenceRoot, ReferenceSchema, ReferenceTableError, ScriptReferenceTable,
};
use crate::script_host::GCHandle;

const DIGEST_NONZERO_FALLBACK: u64 = 0xa5a5_5a5a_d3c4_b2e1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlanDigest {
    low: u64,
    high: u64,
}

impl PlanDigest {
    pub const fn new(low: u64, high: u64) -> Self {
        Self { low, high }
    }

    pub const fn low(self) -> u64 {
        self.low
    }

    pub const fn high(self) -> u64 {
        self.high
    }

    pub const fn is_zero(self) -> bool {
        self.low == 0 && self.high == 0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreparedTransactionState {
    Prepared,
    Fetched,
    Ready,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetirementReason {
    Sweep = 0,
    Detach = 1,
    Despawn = 2,
    Reload = 3,
    PlayExit = 4,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreparedAdoption {
    local_id: u32,
    table_owner_id: u64,
    reference_id: u64,
    concrete_type_id: u64,
    layout_id: u64,
}

impl PreparedAdoption {
    pub const fn local_id(self) -> u32 {
        self.local_id
    }

    pub const fn table_owner_id(self) -> u64 {
        self.table_owner_id
    }

    pub const fn reference_id(self) -> u64 {
        self.reference_id
    }

    pub const fn concrete_type_id(self) -> u64 {
        self.concrete_type_id
    }

    pub const fn layout_id(self) -> u64 {
        self.layout_id
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreparedRetirement {
    table_owner_id: u64,
    reference_id: u64,
    concrete_type_id: u64,
    layout_id: u64,
    gc_handle: u64,
    reason: RetirementReason,
}

impl PreparedRetirement {
    pub const fn table_owner_id(self) -> u64 {
        self.table_owner_id
    }

    pub const fn reference_id(self) -> u64 {
        self.reference_id
    }

    pub const fn concrete_type_id(self) -> u64 {
        self.concrete_type_id
    }

    pub const fn layout_id(self) -> u64 {
        self.layout_id
    }

    pub const fn gc_handle(self) -> u64 {
        self.gc_handle
    }

    pub const fn reason(self) -> RetirementReason {
        self.reason
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreparedCommitHandle {
    local_id: u32,
    gc_handle: u64,
    table_owner_id: u64,
    reference_id: u64,
    concrete_type_id: u64,
    layout_id: u64,
}

impl PreparedCommitHandle {
    pub const fn new(
        local_id: u32,
        gc_handle: u64,
        table_owner_id: u64,
        reference_id: u64,
        concrete_type_id: u64,
        layout_id: u64,
    ) -> Self {
        Self {
            local_id,
            gc_handle,
            table_owner_id,
            reference_id,
            concrete_type_id,
            layout_id,
        }
    }

    pub const fn local_id(self) -> u32 {
        self.local_id
    }

    pub const fn gc_handle(self) -> u64 {
        self.gc_handle
    }

    pub const fn table_owner_id(self) -> u64 {
        self.table_owner_id
    }

    pub const fn reference_id(self) -> u64 {
        self.reference_id
    }

    pub const fn concrete_type_id(self) -> u64 {
        self.concrete_type_id
    }

    pub const fn layout_id(self) -> u64 {
        self.layout_id
    }
}

#[derive(Debug)]
pub struct PreparedReferenceTransaction {
    base_owner: ReferenceOwnerId,
    base_revision: u64,
    staged_table: ScriptReferenceTable,
    source: ReferenceMutationSource,
    source_payload: ReferencePayload,
    adoptions: Vec<PreparedAdoption>,
    retirements: Vec<PreparedRetirement>,
    state: PreparedTransactionState,
    sweep_staged: bool,
    digest: PlanDigest,
    retirement_digest: PlanDigest,
}

impl PreparedReferenceTransaction {
    pub fn prepare_existing(
        live: &ScriptReferenceTable,
        source: ReferenceMutationSource,
        script_payload: Option<&ReferencePayload>,
        patches: &[ReferenceMutationPatch],
        nodes: &[DetachedReferenceNode],
        external_owner: Option<ReferenceOwnerId>,
    ) -> Result<Self, PreparedTransactionError> {
        let base_owner = live.owner();
        let base_revision = live.revision();
        let mut staged_table = live.staged_snapshot();
        let mutation =
            staged_table.apply_mutation(source, script_payload, patches, nodes, external_owner)?;
        let source_payload = mutation.payload().clone();
        let adoptions = map_adoptions(staged_table.owner(), mutation.adopted())?;
        let retirements = Vec::new();
        let digest = digest_plan(base_owner, &adoptions, &retirements, &source_payload)?;
        let retirement_digest = digest_retirements(digest, &retirements)?;
        Ok(Self {
            base_owner,
            base_revision,
            staged_table,
            source,
            source_payload,
            adoptions,
            retirements,
            state: PreparedTransactionState::Prepared,
            sweep_staged: false,
            digest,
            retirement_digest,
        })
    }

    pub fn prepare_new_script_table(
        schema: Arc<ReferenceSchema>,
        entity: Entity,
        source: ReferenceMutationSource,
        script_payload: &ReferencePayload,
        patches: &[ReferenceMutationPatch],
        nodes: &[DetachedReferenceNode],
    ) -> Result<Self, PreparedTransactionError> {
        if source.owner_kind() != SerializedTypeOwnerKind::Script {
            return Err(PreparedTransactionError::NewTableRequiresScriptSource);
        }
        let mut staged_table = ScriptReferenceTable::new(schema);
        staged_table.bind_entity(entity)?;
        let base_owner = staged_table.owner();
        let mutation =
            staged_table.apply_mutation(source, Some(script_payload), patches, nodes, None)?;
        let source_payload = mutation.payload().clone();
        let adoptions = map_adoptions(staged_table.owner(), mutation.adopted())?;
        let retirements = Vec::new();
        let digest = digest_plan(base_owner, &adoptions, &retirements, &source_payload)?;
        let retirement_digest = digest_retirements(digest, &retirements)?;
        Ok(Self {
            base_owner,
            base_revision: 0,
            staged_table,
            source,
            source_payload,
            adoptions,
            retirements,
            state: PreparedTransactionState::Prepared,
            sweep_staged: false,
            digest,
            retirement_digest,
        })
    }

    pub const fn base_owner(&self) -> ReferenceOwnerId {
        self.base_owner
    }

    pub const fn base_revision(&self) -> u64 {
        self.base_revision
    }

    pub const fn source_kind(&self) -> SerializedTypeOwnerKind {
        self.source.owner_kind()
    }

    pub const fn source(&self) -> ReferenceMutationSource {
        self.source
    }

    pub fn source_payload(&self) -> &ReferencePayload {
        &self.source_payload
    }

    pub fn staged_table(&self) -> &ScriptReferenceTable {
        &self.staged_table
    }

    pub const fn state(&self) -> PreparedTransactionState {
        self.state
    }

    pub const fn digest(&self) -> PlanDigest {
        self.digest
    }

    pub const fn retirement_digest(&self) -> PlanDigest {
        self.retirement_digest
    }

    pub fn adoptions(&self) -> &[PreparedAdoption] {
        &self.adoptions
    }

    pub fn retirements(&self) -> &[PreparedRetirement] {
        &self.retirements
    }

    pub fn stage_mark_and_sweep(
        &mut self,
        roots: &[ReferenceRoot],
    ) -> Result<(), PreparedTransactionError> {
        if self.state != PreparedTransactionState::Prepared {
            return Err(PreparedTransactionError::PlanAlreadyFetched);
        }
        if self.sweep_staged {
            return Err(PreparedTransactionError::SweepAlreadyStaged);
        }
        let owner = self.staged_table.owner();
        let collected = self.staged_table.mark_and_sweep(roots)?;
        let collected_ids = collected
            .iter()
            .map(|entry| entry.id().get())
            .collect::<BTreeSet<_>>();
        self.adoptions
            .retain(|adoption| !collected_ids.contains(&adoption.reference_id));
        self.retirements = map_retirements(owner, &collected, RetirementReason::Sweep);
        self.digest = digest_plan(
            self.base_owner,
            &self.adoptions,
            &self.retirements,
            &self.source_payload,
        )?;
        self.retirement_digest = digest_retirements(self.digest, &self.retirements)?;
        self.sweep_staged = true;
        Ok(())
    }

    pub fn mark_fetched(&mut self) -> Result<(), PreparedTransactionError> {
        if self.state != PreparedTransactionState::Prepared {
            return Err(PreparedTransactionError::PlanAlreadyFetched);
        }
        if !self.sweep_staged {
            return Err(PreparedTransactionError::SweepNotStaged);
        }
        self.state = PreparedTransactionState::Fetched;
        Ok(())
    }

    pub fn validate_commit(
        &mut self,
        plan_digest: PlanDigest,
        retirement_digest: PlanDigest,
        validated_retirement_count: u32,
        handles: &[PreparedCommitHandle],
    ) -> Result<(), PreparedTransactionError> {
        if self.state != PreparedTransactionState::Fetched {
            return Err(PreparedTransactionError::PlanNotFetched);
        }
        if plan_digest != self.digest {
            return Err(PreparedTransactionError::PlanDigestMismatch);
        }
        let actual_retirement_count =
            usize::try_from(validated_retirement_count).map_err(|_| {
                PreparedTransactionError::RetirementCountMismatch {
                    expected: self.retirements.len(),
                    actual: usize::MAX,
                }
            })?;
        if actual_retirement_count != self.retirements.len() {
            return Err(PreparedTransactionError::RetirementCountMismatch {
                expected: self.retirements.len(),
                actual: actual_retirement_count,
            });
        }
        if retirement_digest != self.retirement_digest {
            return Err(PreparedTransactionError::RetirementDigestMismatch);
        }
        self.install_adoption_handles(handles)?;
        self.state = PreparedTransactionState::Ready;
        Ok(())
    }

    pub fn validated_commit(
        &self,
        plan_digest: PlanDigest,
        retirement_digest: PlanDigest,
        validated_retirement_count: u32,
        handles: &[PreparedCommitHandle],
    ) -> Result<Self, PreparedTransactionError> {
        let mut validated = Self {
            base_owner: self.base_owner,
            base_revision: self.base_revision,
            staged_table: self.staged_table.staged_snapshot(),
            source: self.source,
            source_payload: self.source_payload.clone(),
            adoptions: self.adoptions.clone(),
            retirements: self.retirements.clone(),
            state: self.state,
            sweep_staged: self.sweep_staged,
            digest: self.digest,
            retirement_digest: self.retirement_digest,
        };
        validated.validate_commit(
            plan_digest,
            retirement_digest,
            validated_retirement_count,
            handles,
        )?;
        Ok(validated)
    }

    pub fn commit_existing(
        self,
        live: &mut ScriptReferenceTable,
    ) -> Result<ReferencePayload, PreparedTransactionError> {
        if self.state != PreparedTransactionState::Ready {
            return Err(PreparedTransactionError::PlanNotReady);
        }
        live.commit_staged(self.base_owner, self.base_revision, self.staged_table)?;
        Ok(self.source_payload)
    }

    pub fn into_committed_existing(
        self,
        live: &ScriptReferenceTable,
    ) -> Result<(ScriptReferenceTable, ReferencePayload), PreparedTransactionError> {
        if self.state != PreparedTransactionState::Ready {
            return Err(PreparedTransactionError::PlanNotReady);
        }
        let mut committed = live.staged_snapshot();
        committed.commit_staged(self.base_owner, self.base_revision, self.staged_table)?;
        Ok((committed, self.source_payload))
    }

    pub fn into_new_table(
        self,
    ) -> Result<(ScriptReferenceTable, ReferencePayload), PreparedTransactionError> {
        if self.state != PreparedTransactionState::Ready {
            return Err(PreparedTransactionError::PlanNotReady);
        }
        if self.base_revision != 0 {
            return Err(PreparedTransactionError::ExpectedNewTable);
        }
        Ok((self.staged_table, self.source_payload))
    }

    fn install_adoption_handles(
        &mut self,
        handles: &[PreparedCommitHandle],
    ) -> Result<(), PreparedTransactionError> {
        if handles.len() != self.adoptions.len() {
            return Err(PreparedTransactionError::HandleCountMismatch {
                expected: self.adoptions.len(),
                actual: handles.len(),
            });
        }

        let mut forbidden_handles = self
            .staged_table
            .iter()
            .filter_map(|(_, entry)| {
                let handle = entry.gc_handle().0;
                (handle != 0).then_some(handle)
            })
            .collect::<BTreeSet<_>>();
        forbidden_handles.extend(
            self.retirements
                .iter()
                .map(|retirement| retirement.gc_handle)
                .filter(|handle| *handle != 0),
        );
        validate_commit_handles(&self.adoptions, &forbidden_handles, handles)?;

        let mut transaction = self.staged_table.transaction();
        for (adoption, handle) in self.adoptions.iter().zip(handles) {
            let reference_id = ReferenceId::new(adoption.reference_id)?;
            let winner =
                transaction.try_install_gc_handle(reference_id, GCHandle(handle.gc_handle))?;
            if winner.0 != handle.gc_handle {
                return Err(PreparedTransactionError::HandleAlreadyInstalled {
                    local_id: handle.local_id,
                });
            }
        }
        transaction.commit()?;
        Ok(())
    }
}

fn map_adoptions(
    owner: ReferenceOwnerId,
    adopted: &[AdoptedReference],
) -> Result<Vec<PreparedAdoption>, PreparedTransactionError> {
    let mut result = adopted
        .iter()
        .map(|entry| {
            let local_id = u32::try_from(entry.local_id())
                .map_err(|_| PreparedTransactionError::LocalIdOutOfRange(entry.local_id()))?;
            if local_id == 0 {
                return Err(PreparedTransactionError::LocalIdOutOfRange(
                    entry.local_id(),
                ));
            }
            Ok(PreparedAdoption {
                local_id,
                table_owner_id: owner.get(),
                reference_id: entry.id().get(),
                concrete_type_id: entry.concrete_type_id(),
                layout_id: entry.layout_id().get(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    result.sort_by_key(|entry| entry.local_id);
    if result
        .windows(2)
        .any(|pair| pair[0].local_id == pair[1].local_id)
    {
        return Err(PreparedTransactionError::DuplicateLocalId);
    }
    Ok(result)
}

fn map_retirements(
    owner: ReferenceOwnerId,
    collected: &[CollectedReference],
    reason: RetirementReason,
) -> Vec<PreparedRetirement> {
    let mut retirements = collected
        .iter()
        .filter(|entry| entry.entry().gc_handle().0 != 0)
        .map(|entry| PreparedRetirement {
            table_owner_id: owner.get(),
            reference_id: entry.id().get(),
            concrete_type_id: entry.entry().concrete_type_id(),
            layout_id: entry.entry().layout_id().get(),
            gc_handle: entry.entry().gc_handle().0,
            reason,
        })
        .collect::<Vec<_>>();
    retirements.sort_by_key(|entry| (entry.table_owner_id, entry.reference_id));
    retirements
}

fn validate_commit_handles(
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
        if handle.gc_handle == 0
            || forbidden_handles.contains(&handle.gc_handle)
            || !unique.insert(handle.gc_handle)
        {
            return Err(PreparedTransactionError::InvalidAdoptionHandle {
                local_id: handle.local_id,
                handle: handle.gc_handle,
            });
        }
    }
    Ok(())
}

fn digest_plan(
    table_owner: ReferenceOwnerId,
    adoptions: &[PreparedAdoption],
    retirements: &[PreparedRetirement],
    payload: &ReferencePayload,
) -> Result<PlanDigest, PreparedTransactionError> {
    let bytes = encode_plan_bytes(table_owner, adoptions, retirements, payload)?;
    Ok(hash128(&bytes))
}

fn encode_plan_bytes(
    table_owner: ReferenceOwnerId,
    adoptions: &[PreparedAdoption],
    retirements: &[PreparedRetirement],
    payload: &ReferencePayload,
) -> Result<Vec<u8>, PreparedTransactionError> {
    let mut bytes = CanonicalDigestBytes::new(b"acacia-script-plan-v1\0");
    bytes.write_u64(table_owner.get());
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

fn digest_retirements(
    plan_digest: PlanDigest,
    retirements: &[PreparedRetirement],
) -> Result<PlanDigest, PreparedTransactionError> {
    let bytes = encode_retirement_ack_bytes(plan_digest, retirements)?;
    Ok(hash128(&bytes))
}

fn encode_retirement_ack_bytes(
    plan_digest: PlanDigest,
    retirements: &[PreparedRetirement],
) -> Result<Vec<u8>, PreparedTransactionError> {
    let mut bytes = CanonicalDigestBytes::new(b"acacia-script-retirement-ack-v1\0");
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
    let mut bytes = CanonicalDigestBytes::new(b"acacia-script-terminal-v1\0");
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
    if folded == 0 {
        DIGEST_NONZERO_FALLBACK
    } else {
        folded
    }
}

fn hash128(bytes: &[u8]) -> PlanDigest {
    let hash = xxhash_rust::xxh3::xxh3_128(bytes);
    PlanDigest::new(hash as u64, (hash >> 64) as u64)
}

struct CanonicalDigestBytes {
    bytes: Vec<u8>,
}

impl CanonicalDigestBytes {
    fn new(domain: &[u8]) -> Self {
        Self {
            bytes: domain.to_vec(),
        }
    }

    fn write_u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn write_u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn write_len(&mut self, length: usize) -> Result<(), PreparedTransactionError> {
        self.write_u32(
            u32::try_from(length)
                .map_err(|_| PreparedTransactionError::DigestLengthOutOfRange(length))?,
        );
        Ok(())
    }

    fn write_bytes(&mut self, value: &[u8]) -> Result<(), PreparedTransactionError> {
        self.write_len(value.len())?;
        self.bytes.extend_from_slice(value);
        Ok(())
    }

    fn write_payload(
        &mut self,
        payload: &ReferencePayload,
    ) -> Result<(), PreparedTransactionError> {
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

    fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

#[derive(Debug, Error)]
pub enum PreparedTransactionError {
    #[error(transparent)]
    Reference(#[from] ReferenceTableError),
    #[error("a new reference table can only be prepared for a script source")]
    NewTableRequiresScriptSource,
    #[error("the staged mark/sweep plan has already been derived")]
    SweepAlreadyStaged,
    #[error("the prepared plan has not staged mark/sweep")]
    SweepNotStaged,
    #[error("the prepared plan has already been fetched")]
    PlanAlreadyFetched,
    #[error("the prepared plan must be fetched before commit validation")]
    PlanNotFetched,
    #[error("the prepared plan must be fully validated before commit")]
    PlanNotReady,
    #[error("prepared plan digest does not match")]
    PlanDigestMismatch,
    #[error("prepared retirement acknowledgement digest does not match")]
    RetirementDigestMismatch,
    #[error("prepared plan expected {expected} validated retirements, got {actual}")]
    RetirementCountMismatch { expected: usize, actual: usize },
    #[error("prepared plan expected {expected} adoption handles, got {actual}")]
    HandleCountMismatch { expected: usize, actual: usize },
    #[error("invalid or aliased adoption handle {handle:#018x} for local RID {local_id}")]
    InvalidAdoptionHandle { local_id: u32, handle: u64 },
    #[error("commit handle identity does not match adopted local RID {local_id}")]
    AdoptionIdentityMismatch { local_id: u32 },
    #[error("adopted local RID {local_id} already has a different handle")]
    HandleAlreadyInstalled { local_id: u32 },
    #[error("detached local RID {0} does not fit the nonzero packet u32 identity space")]
    LocalIdOutOfRange(u64),
    #[error("detached adoption local RID is duplicated")]
    DuplicateLocalId,
    #[error("staged adoption RID {reference_id} is absent from its table")]
    MissingStagedAdoption { reference_id: u64 },
    #[error("canonical transaction digest length {0} exceeds u32")]
    DigestLengthOutOfRange(usize),
    #[error("prepared transaction targets an existing table, not a new table")]
    ExpectedNewTable,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn adoption(local_id: u32, reference_id: u64) -> PreparedAdoption {
        PreparedAdoption {
            local_id,
            table_owner_id: 7,
            reference_id,
            concrete_type_id: 11 + u64::from(local_id),
            layout_id: 21 + u64::from(local_id),
        }
    }

    fn handle(adoption: PreparedAdoption, gc_handle: u64) -> PreparedCommitHandle {
        PreparedCommitHandle::new(
            adoption.local_id,
            gc_handle,
            adoption.table_owner_id,
            adoption.reference_id,
            adoption.concrete_type_id,
            adoption.layout_id,
        )
    }

    fn retirement(reason: RetirementReason) -> PreparedRetirement {
        PreparedRetirement {
            table_owner_id: 7,
            reference_id: 9,
            concrete_type_id: 11,
            layout_id: 13,
            gc_handle: 15,
            reason,
        }
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn canonical_transaction_bytes_and_xxh3_digests_are_frozen() {
        let table_owner = ReferenceOwnerId::new(0x0102_0304_0506_0708).unwrap();
        let payload = ReferencePayload::new(
            vec![0xaa, 0xbb, 0xcc],
            BTreeMap::from([
                ("alpha".to_owned(), vec![0x01, 0x02]),
                ("z".to_owned(), vec![0xff]),
            ]),
        );
        let adoptions = [
            PreparedAdoption {
                local_id: 1,
                table_owner_id: table_owner.get(),
                reference_id: 0x1112_1314_1516_1718,
                concrete_type_id: 0x2122_2324_2526_2728,
                layout_id: 0x3132_3334_3536_3738,
            },
            PreparedAdoption {
                local_id: 2,
                table_owner_id: table_owner.get(),
                reference_id: 0x4142_4344_4546_4748,
                concrete_type_id: 0x5152_5354_5556_5758,
                layout_id: 0x6162_6364_6566_6768,
            },
        ];
        let retirements = [PreparedRetirement {
            table_owner_id: table_owner.get(),
            reference_id: 0x7172_7374_7576_7778,
            concrete_type_id: 0x8182_8384_8586_8788,
            layout_id: 0x9192_9394_9596_9798,
            gc_handle: 0xa1a2_a3a4_a5a6_a7a8,
            reason: RetirementReason::Reload,
        }];

        let plan_bytes =
            encode_plan_bytes(table_owner, &adoptions, &retirements, &payload).unwrap();
        assert_eq!(
            hex(&plan_bytes),
            "6163616369612d7363726970742d706c616e2d763100080706050403020103000000aabbcc0200000005000000616c706861020000000102010000007a01000000ff02000000010000000807060504030201181716151413121128272625242322213837363534333231020000000807060504030201484746454443424158575655545352516867666564636261010000000807060504030201787776757473727188878685848382819897969594939291a8a7a6a5a4a3a2a103000000"
        );
        let plan_digest = hash128(&plan_bytes);
        assert_eq!(
            plan_digest,
            PlanDigest::new(0xcdc7_2c6b_bc45_b97c, 0x6fbd_f358_d738_c7d8)
        );

        let retirement_bytes = encode_retirement_ack_bytes(plan_digest, &retirements).unwrap();
        assert_eq!(
            hex(&retirement_bytes),
            "6163616369612d7363726970742d7265746972656d656e742d61636b2d7631007cb945bc6b2cc7cdd8c738d758f3bd6f010000000807060504030201787776757473727188878685848382819897969594939291a8a7a6a5a4a3a2a103000000"
        );
        assert_eq!(
            hash128(&retirement_bytes),
            PlanDigest::new(0x0a57_d056_4664_0b96, 0xc91c_2466_cd70_d3b1)
        );
        assert_eq!(
            terminal_digest(
                plan_digest,
                0x0101_0101_0101_0101,
                0x0202_0202_0202_0202,
                0x0303_0303_0303_0303,
                table_owner.get(),
                2,
                1,
            ),
            0x7b9c_d678_e265_3ccd
        );
    }

    #[test]
    fn retirement_digest_is_framed_stable_and_binds_every_field() {
        let first = retirement(RetirementReason::Sweep);
        let plan = PlanDigest::new(1, 2);
        let digest = digest_retirements(plan, &[first]).unwrap();
        assert!(!digest.is_zero());
        assert_eq!(digest, digest_retirements(plan, &[first]).unwrap());

        let mut changed = first;
        changed.reason = RetirementReason::Reload;
        assert_ne!(digest, digest_retirements(plan, &[changed]).unwrap());
        changed = first;
        changed.concrete_type_id += 1;
        assert_ne!(digest, digest_retirements(plan, &[changed]).unwrap());
        changed = first;
        changed.layout_id += 1;
        assert_ne!(digest, digest_retirements(plan, &[changed]).unwrap());
        assert_ne!(digest, digest_retirements(plan, &[]).unwrap());
    }

    #[test]
    fn payload_digest_framing_rejects_variable_boundary_ambiguity() {
        let mut first_dynamic = BTreeMap::new();
        first_dynamic.insert("a".to_owned(), b"bc".to_vec());
        let first = ReferencePayload::new(Vec::new(), first_dynamic);
        let mut second_dynamic = BTreeMap::new();
        second_dynamic.insert("ab".to_owned(), b"c".to_vec());
        let second = ReferencePayload::new(Vec::new(), second_dynamic);

        let mut first_digest = CanonicalDigestBytes::new(b"payload-test");
        first_digest.write_payload(&first).unwrap();
        let mut second_digest = CanonicalDigestBytes::new(b"payload-test");
        second_digest.write_payload(&second).unwrap();
        assert_ne!(first_digest.finish(), second_digest.finish());
    }

    #[test]
    fn full_commit_handle_identity_and_global_aliases_are_rejected() {
        let first = adoption(1, 9);
        let second = adoption(2, 10);
        let adoptions = [first, second];
        let forbidden = BTreeSet::from([70]);
        let valid = [handle(first, 71), handle(second, 72)];
        validate_commit_handles(&adoptions, &forbidden, &valid).unwrap();

        let mut wrong_identity = valid;
        wrong_identity[0].layout_id += 1;
        assert!(matches!(
            validate_commit_handles(&adoptions, &forbidden, &wrong_identity),
            Err(PreparedTransactionError::AdoptionIdentityMismatch { local_id: 1 })
        ));

        let aliased_existing = [handle(first, 70), handle(second, 72)];
        assert!(matches!(
            validate_commit_handles(&adoptions, &forbidden, &aliased_existing),
            Err(PreparedTransactionError::InvalidAdoptionHandle {
                local_id: 1,
                handle: 70
            })
        ));

        let duplicate = [handle(first, 71), handle(second, 71)];
        assert!(matches!(
            validate_commit_handles(&adoptions, &forbidden, &duplicate),
            Err(PreparedTransactionError::InvalidAdoptionHandle {
                local_id: 2,
                handle: 71
            })
        ));
    }

    #[test]
    fn commit_validation_is_stateful_and_digest_exact() {
        let table = ScriptReferenceTable::new(Arc::new(ReferenceSchema::empty()));
        let owner = table.owner();
        let retirements = Vec::new();
        let retirement_digest = digest_retirements(PlanDigest::new(1, 2), &retirements).unwrap();
        let mut transaction = PreparedReferenceTransaction {
            base_owner: owner,
            base_revision: 0,
            staged_table: table,
            source: ReferenceMutationSource::script(5),
            source_payload: ReferencePayload::default(),
            adoptions: Vec::new(),
            retirements,
            state: PreparedTransactionState::Prepared,
            sweep_staged: true,
            digest: PlanDigest::new(1, 2),
            retirement_digest,
        };

        assert!(matches!(
            transaction.validate_commit(PlanDigest::new(1, 2), retirement_digest, 0, &[]),
            Err(PreparedTransactionError::PlanNotFetched)
        ));
        transaction.mark_fetched().unwrap();
        assert!(matches!(
            transaction.validate_commit(PlanDigest::new(2, 1), retirement_digest, 0, &[]),
            Err(PreparedTransactionError::PlanDigestMismatch)
        ));
        transaction
            .validate_commit(PlanDigest::new(1, 2), retirement_digest, 0, &[])
            .unwrap();
        assert_eq!(transaction.state(), PreparedTransactionState::Ready);
        assert!(matches!(
            transaction.validate_commit(PlanDigest::new(1, 2), retirement_digest, 0, &[]),
            Err(PreparedTransactionError::PlanNotFetched)
        ));
    }

    #[test]
    fn validated_commit_leaves_the_retryable_transaction_fetched() {
        let table = ScriptReferenceTable::new(Arc::new(ReferenceSchema::empty()));
        let owner = table.owner();
        let retirements = Vec::new();
        let digest = PlanDigest::new(1, 2);
        let retirement_digest = digest_retirements(digest, &retirements).unwrap();
        let mut transaction = PreparedReferenceTransaction {
            base_owner: owner,
            base_revision: 0,
            staged_table: table,
            source: ReferenceMutationSource::script(5),
            source_payload: ReferencePayload::default(),
            adoptions: Vec::new(),
            retirements,
            state: PreparedTransactionState::Prepared,
            sweep_staged: true,
            digest,
            retirement_digest,
        };
        transaction.mark_fetched().unwrap();

        let validated = transaction
            .validated_commit(digest, retirement_digest, 0, &[])
            .unwrap();

        assert_eq!(transaction.state(), PreparedTransactionState::Fetched);
        assert_eq!(validated.state(), PreparedTransactionState::Ready);
        assert!(transaction
            .validated_commit(digest, retirement_digest, 0, &[])
            .is_ok());
    }

    #[test]
    fn terminal_receipt_digest_is_nonzero_and_revision_sensitive() {
        let plan = PlanDigest::new(1, 2);
        let first = terminal_digest(plan, 3, 4, 5, 6, 7, 8);
        assert_ne!(first, 0);
        assert_ne!(first, terminal_digest(plan, 4, 4, 5, 6, 7, 8));
    }
}

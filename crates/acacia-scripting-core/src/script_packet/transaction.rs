use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_core::Entity;
use thiserror::Error;

use acacia_script_fields::field_map::SerializedTypeOwnerKind;
use acacia_script_fields::reference_table::GCHandle;
use acacia_script_fields::reference_table::{
    AdoptedReference, CollectedReference, DetachedReferenceNode, ReferenceId,
    ReferenceMutationPatch, ReferenceMutationSource, ReferenceOwnerId, ReferencePayload,
    ReferenceRoot, ReferenceSchema, ReferenceTableError, ScriptReferenceTable,
};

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

include!("transaction/digests.rs");
include!("transaction/error.rs");
#[cfg(test)]
#[path = "../tests/script_packet/transaction/mod.rs"]
mod tests;

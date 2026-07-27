use std::collections::{BTreeMap, BTreeSet};

use crate::{RequirementId, ValidationCatalog};

use super::{SpecificationCandidate, SpecificationCandidateId, SpecificationSnapshot};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecificationTriageDecision {
    MappedRequirement {
        requirement_id: RequirementId,
    },
    Duplicate {
        canonical_candidate_id: SpecificationCandidateId,
        rationale: String,
    },
    NonRequirement {
        rationale: String,
    },
    RejectedStale {
        rationale: String,
    },
    Contradictory {
        rationale: String,
    },
    Disputed {
        rationale: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecificationTriageState {
    Pending,
    Decided(SpecificationTriageDecision),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidatePresence {
    Active,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateVersion {
    pub snapshot_digest: String,
    pub candidate: SpecificationCandidate,
    pub triage: SpecificationTriageState,
    pub presence: CandidatePresence,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionRecord {
    pub snapshot_digest: String,
    pub decision: SpecificationTriageDecision,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecificationCandidateRecord {
    pub candidate: SpecificationCandidate,
    pub triage: SpecificationTriageState,
    pub presence: CandidatePresence,
    pub first_seen_snapshot: String,
    pub last_seen_snapshot: String,
    pub removed_in_snapshot: Option<String>,
    pub versions: Vec<CandidateVersion>,
    pub decisions: Vec<DecisionRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpecificationTriageLedger {
    records: BTreeMap<SpecificationCandidateId, SpecificationCandidateRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpecificationReconciliation {
    pub added: Vec<SpecificationCandidateId>,
    pub changed: Vec<SpecificationCandidateId>,
    pub restored: Vec<SpecificationCandidateId>,
    pub removed: Vec<SpecificationCandidateId>,
}

impl SpecificationTriageLedger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reconcile(&mut self, snapshot: &SpecificationSnapshot) -> SpecificationReconciliation {
        let mut result = SpecificationReconciliation::default();
        let active_ids = snapshot
            .candidates
            .iter()
            .map(|candidate| candidate.id.clone())
            .collect::<BTreeSet<_>>();

        for candidate in &snapshot.candidates {
            match self.records.get_mut(&candidate.id) {
                None => {
                    let id = candidate.id.clone();
                    self.records.insert(
                        id.clone(),
                        SpecificationCandidateRecord {
                            candidate: candidate.clone(),
                            triage: SpecificationTriageState::Pending,
                            presence: CandidatePresence::Active,
                            first_seen_snapshot: snapshot.digest.clone(),
                            last_seen_snapshot: snapshot.digest.clone(),
                            removed_in_snapshot: None,
                            versions: Vec::new(),
                            decisions: Vec::new(),
                        },
                    );
                    result.added.push(id);
                }
                Some(record) => {
                    let was_removed = record.presence == CandidatePresence::Removed;
                    let changed = record.candidate.content_digest != candidate.content_digest;
                    if was_removed || changed {
                        record.versions.push(CandidateVersion {
                            snapshot_digest: record.last_seen_snapshot.clone(),
                            candidate: record.candidate.clone(),
                            triage: record.triage.clone(),
                            presence: record.presence,
                        });
                    }
                    if changed {
                        record.triage = SpecificationTriageState::Pending;
                        result.changed.push(candidate.id.clone());
                    } else if was_removed {
                        record.triage = SpecificationTriageState::Pending;
                        result.restored.push(candidate.id.clone());
                    }
                    record.candidate = candidate.clone();
                    record.presence = CandidatePresence::Active;
                    record.last_seen_snapshot = snapshot.digest.clone();
                    record.removed_in_snapshot = None;
                }
            }
        }

        for (id, record) in &mut self.records {
            if record.presence == CandidatePresence::Active && !active_ids.contains(id) {
                record.versions.push(CandidateVersion {
                    snapshot_digest: record.last_seen_snapshot.clone(),
                    candidate: record.candidate.clone(),
                    triage: record.triage.clone(),
                    presence: CandidatePresence::Active,
                });
                record.presence = CandidatePresence::Removed;
                record.removed_in_snapshot = Some(snapshot.digest.clone());
                result.removed.push(id.clone());
            }
        }

        result
    }

    pub fn decide(
        &mut self,
        candidate_id: &SpecificationCandidateId,
        decision: SpecificationTriageDecision,
        catalog: &ValidationCatalog,
    ) -> Result<(), SpecificationTriageError> {
        validate_decision(candidate_id, &decision, &self.records, catalog)?;
        let record = self
            .records
            .get_mut(candidate_id)
            .ok_or_else(|| SpecificationTriageError::UnknownCandidate(candidate_id.clone()))?;
        if record.presence == CandidatePresence::Removed {
            return Err(SpecificationTriageError::RemovedCandidate(
                candidate_id.clone(),
            ));
        }
        record.decisions.push(DecisionRecord {
            snapshot_digest: record.last_seen_snapshot.clone(),
            decision: decision.clone(),
        });
        record.triage = SpecificationTriageState::Decided(decision);
        Ok(())
    }

    pub fn record(
        &self,
        candidate_id: &SpecificationCandidateId,
    ) -> Option<&SpecificationCandidateRecord> {
        self.records.get(candidate_id)
    }

    pub fn records(&self) -> &BTreeMap<SpecificationCandidateId, SpecificationCandidateRecord> {
        &self.records
    }

    pub fn pending_active_ids(&self) -> Vec<&SpecificationCandidateId> {
        self.records
            .iter()
            .filter_map(|(id, record)| {
                (record.presence == CandidatePresence::Active
                    && record.triage == SpecificationTriageState::Pending)
                    .then_some(id)
            })
            .collect()
    }

    pub fn active_triage_is_complete(&self, catalog: &ValidationCatalog) -> bool {
        self.records.iter().all(|(candidate_id, record)| {
            if record.presence != CandidatePresence::Active {
                return true;
            }
            let SpecificationTriageState::Decided(decision) = &record.triage else {
                return false;
            };
            validate_decision(candidate_id, decision, &self.records, catalog).is_ok()
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecificationTriageError {
    UnknownCandidate(SpecificationCandidateId),
    RemovedCandidate(SpecificationCandidateId),
    UnknownDuplicateTarget(SpecificationCandidateId),
    RemovedDuplicateTarget(SpecificationCandidateId),
    UnmappedDuplicateTarget(SpecificationCandidateId),
    DuplicateTargetsSelf(SpecificationCandidateId),
    UnknownRequirement(RequirementId),
    EmptyRationale,
}

impl std::fmt::Display for SpecificationTriageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownCandidate(id) => {
                write!(formatter, "unknown specification candidate `{id}`")
            }
            Self::RemovedCandidate(id) => {
                write!(
                    formatter,
                    "removed specification candidate `{id}` cannot be triaged"
                )
            }
            Self::UnknownDuplicateTarget(id) => {
                write!(formatter, "unknown duplicate target candidate `{id}`")
            }
            Self::RemovedDuplicateTarget(id) => {
                write!(
                    formatter,
                    "removed candidate `{id}` cannot be a duplicate target"
                )
            }
            Self::UnmappedDuplicateTarget(id) => {
                write!(
                    formatter,
                    "duplicate target candidate `{id}` is not mapped to a catalog requirement"
                )
            }
            Self::DuplicateTargetsSelf(id) => {
                write!(
                    formatter,
                    "specification candidate `{id}` cannot duplicate itself"
                )
            }
            Self::UnknownRequirement(id) => {
                write!(formatter, "unknown catalog requirement `{id}`")
            }
            Self::EmptyRationale => formatter.write_str("triage rationale must not be empty"),
        }
    }
}

impl std::error::Error for SpecificationTriageError {}

fn validate_decision(
    candidate_id: &SpecificationCandidateId,
    decision: &SpecificationTriageDecision,
    records: &BTreeMap<SpecificationCandidateId, SpecificationCandidateRecord>,
    catalog: &ValidationCatalog,
) -> Result<(), SpecificationTriageError> {
    if !records.contains_key(candidate_id) {
        return Err(SpecificationTriageError::UnknownCandidate(
            candidate_id.clone(),
        ));
    }
    match decision {
        SpecificationTriageDecision::MappedRequirement { requirement_id } => {
            if catalog.requirement(requirement_id).is_none() {
                return Err(SpecificationTriageError::UnknownRequirement(
                    requirement_id.clone(),
                ));
            }
            Ok(())
        }
        SpecificationTriageDecision::Duplicate {
            canonical_candidate_id,
            rationale,
        } => {
            require_rationale(rationale)?;
            if canonical_candidate_id == candidate_id {
                return Err(SpecificationTriageError::DuplicateTargetsSelf(
                    candidate_id.clone(),
                ));
            }
            let canonical = records.get(canonical_candidate_id).ok_or_else(|| {
                SpecificationTriageError::UnknownDuplicateTarget(canonical_candidate_id.clone())
            })?;
            if canonical.presence != CandidatePresence::Active {
                return Err(SpecificationTriageError::RemovedDuplicateTarget(
                    canonical_candidate_id.clone(),
                ));
            }
            let SpecificationTriageState::Decided(SpecificationTriageDecision::MappedRequirement {
                requirement_id,
            }) = &canonical.triage
            else {
                return Err(SpecificationTriageError::UnmappedDuplicateTarget(
                    canonical_candidate_id.clone(),
                ));
            };
            if catalog.requirement(requirement_id).is_none() {
                return Err(SpecificationTriageError::UnknownRequirement(
                    requirement_id.clone(),
                ));
            }
            Ok(())
        }
        SpecificationTriageDecision::NonRequirement { rationale }
        | SpecificationTriageDecision::RejectedStale { rationale }
        | SpecificationTriageDecision::Contradictory { rationale }
        | SpecificationTriageDecision::Disputed { rationale } => require_rationale(rationale),
    }
}

fn require_rationale(rationale: &str) -> Result<(), SpecificationTriageError> {
    if rationale.trim().is_empty() {
        Err(SpecificationTriageError::EmptyRationale)
    } else {
        Ok(())
    }
}

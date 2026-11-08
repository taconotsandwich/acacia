#![forbid(unsafe_code)]

pub mod acceptance_summary;
mod assessment;
mod catalog;
mod catalog_digest;
mod completeness;
mod domain_shard;
mod evidence;
mod evidence_bundle;
mod evidence_digest;
mod evidence_error;
mod evidence_target;
mod evidence_validation;
mod id;
mod model;
mod mutation;
mod projection;
mod provenance;
mod seed;
mod specification;
pub mod target_runtime;

pub use assessment::{AssessmentError, CatalogAssessment, RequirementAssessment};
pub use catalog::{CatalogIssue, CatalogValidationError, ValidationCatalog};
pub use catalog_digest::CatalogParseError;
pub use completeness::{
    CompletenessExclusion, CompletenessFinding, CompletenessFindingKind, CompletenessInputError,
    CompletenessInventory, CompletenessInventoryParseError, CompletenessRatchet,
    CompletenessReport, CompletenessSubject, ConfigurationIdentity, ConfigurationReachability,
    CoverageMapping, EvidenceRegistration, WorkspaceSubject,
};
pub use domain_shard::{
    DomainShardId, DomainShardIdError, DomainShardIssue, DomainShardMergeError,
    DomainShardMergeIssue, DomainShardParseError, DomainShardValidationError,
    GherkinScenarioBinding, GherkinScenarioId, GherkinScenarioIdError, ValidationDomainShard,
    merge_domain_shards,
};
pub use evidence::{
    EvidenceArtifact, EvidenceMapping, EvidenceSubject, NegativeControlEvidence,
    NegativeControlOutcome, RunIdentity,
};
pub use evidence_bundle::{
    EvidenceBundle, EvidenceBundleParseError, EvidenceBundleSet, EvidenceBundleSetParseError,
    EvidenceMergeError, EvidenceMergeMode,
};
pub use evidence_digest::EvidenceDigest;
pub use evidence_error::{EvidenceIssue, EvidenceValidationError, ObservationKind};
pub use evidence_target::TargetCardinality;
pub use id::{
    EvidenceDefinitionId, EvidenceDefinitionIdError, MutationId, MutationIdError,
    NegativeControlId, NegativeControlIdError, OracleId, OracleIdError, RequirementId,
    RequirementIdError,
};
pub use model::{
    CatalogCompleteness, NegativeControl, Oracle, OracleClass, OracleClassError,
    OracleIndependence, OracleStrength, RequiredEvidence, Requirement, RequirementCriticality,
    RequirementInventory, SourceAuthority, SourceDisposition, SourceProvenance, SourceUse,
    ValidationOutcome, VerificationBoundary,
};
pub use mutation::{
    ControlStimulus, ExpiredMutationInput, MutationEvidence, MutationEvidenceError,
    MutationOutcome, MutationSource,
};
pub use projection::{
    ActionBinding, ActionDisposition, CatalogProjection, ProjectedAction,
    ProjectedEvidenceDefinition, ProjectedVerifierStep, ProjectionBindingKind,
    ProjectionBuildError, ProjectionCacheError, ProjectionCacheRecord, ProjectionInput,
    ProjectionInputKind, VerifierCommand, VerifierStepBinding,
};
pub use provenance::{
    GitCommit, GitCommitError, NamedDigest, RepositoryState, RunProvenance, RunProvenanceInput,
    RunProvenanceParseError, ToolVersion,
};
pub use seed::representative_catalog;
pub use specification::{
    CandidatePresence, CandidateVersion, DecisionRecord, SpecificationCandidate,
    SpecificationCandidateId, SpecificationCandidateLocation, SpecificationCandidateRecord,
    SpecificationReconciliation, SpecificationScanError, SpecificationScanner,
    SpecificationSnapshot, SpecificationSnapshotSource, SpecificationTriageDecision,
    SpecificationTriageError, SpecificationTriageLedger, SpecificationTriageState,
};

#[cfg(test)]
#[path = "tests/catalog_policy_tests/mod.rs"]
mod catalog_policy_tests;
#[cfg(test)]
#[path = "tests/evidence_bundle_tests/mod.rs"]
mod evidence_bundle_tests;
#[cfg(test)]
#[path = "tests/evidence_tests/mod.rs"]
mod evidence_tests;
#[cfg(test)]
#[path = "tests/model_tests/mod.rs"]
mod model_tests;
#[cfg(test)]
#[path = "tests/negative_control_tests/mod.rs"]
mod negative_control_tests;
#[cfg(test)]
#[path = "tests/projection_tests/mod.rs"]
mod projection_tests;
#[cfg(test)]
#[path = "tests/seed_tests/mod.rs"]
mod seed_tests;
#[cfg(test)]
#[path = "tests/specification_tests/mod.rs"]
mod specification_tests;
#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

mod accumulator;
mod artifact;
mod collector;
mod envelope;
mod failure;
mod format;
mod manual;
mod model;
mod negative_control;
mod observation;
pub(crate) mod outcome;
mod output;
mod record;
mod runtime_metadata;
mod skip;

#[cfg(test)]
use accumulator::EvidenceAccumulator;

pub use artifact::{
    ArtifactLogicalPath, ArtifactLogicalPathError, ArtifactMediaType, ArtifactMediaTypeError,
    ScenarioArtifact, ScenarioArtifactId, ScenarioArtifactIdError, ScenarioArtifactSet,
    ScenarioArtifactSetError,
};
pub use collector::{EvidenceAggregationError, ScenarioEvidenceCollector};
pub use envelope::{
    AutomatedEvidenceEnvelope, AutomatedEvidenceRunView, AutomatedRunAuthority, AutomatedRunSubject,
};
pub(crate) use envelope::{
    AutomatedQualificationProjection, QualificationMutationSource, QualificationNegativeControl,
    QualificationObservationContract, QualificationScenario,
};
pub use failure::{
    HarnessContractCode, HarnessContractCodeError, ProcessExitTerminal, ProcessFailureOutcomeView,
    ScenarioAdapterFailurePhase, ScenarioArtifactFailureKind, ScenarioEvidenceInventoryFailure,
    ScenarioFailure, ScenarioFailureCategory, ScenarioFailureConstructionError,
    ScenarioFailureView, ScenarioHookErrorKind, ScenarioHookPhase, ScenarioNegativeControlFailure,
    ScenarioStepErrorKind, ScenarioStepKind, ScenarioStepPhase,
};
pub use format::FINAL_MARKER;
pub use manual::{
    MANUAL_EVIDENCE_MEDIA_TYPE, ManualEvidenceSubmission, ManualJudgment, ManualJudgmentArtifact,
    ManualJudgmentSummary, ManualReviewerIdentityBasis, ManualScenarioJudgment,
};
pub(crate) use manual::{
    ManualQualificationProjection, ManualQualificationScenario, manual_subject_digest,
};
pub use model::{
    CapabilityDecision, CapabilityDecisionEvidence, CapabilityDecisionEvidenceError,
    ScenarioTeardownEvidence, ScenarioTeardownEvidenceError, ScenarioTeardownNotStarted,
    ScenarioTeardownNotStartedKind,
};
pub use negative_control::{
    NegativeControlAttemptEvidence, NegativeControlEvidence, NegativeControlEvidenceError,
};
pub use observation::{
    AuthorityBindingError, ExpectedValueAuthority, ExpectedValueAuthorityKind, ObservationContract,
    ObservationContractError, ObservationEvaluationError, ObservationExpectation, ObservationId,
    ObservationIdError, ObservationRequirement, ObservationSetContract, ObservationSetError,
    ObservationUnit, ObservationValue, ObservationValueKind, ObservationVerdict,
    ObservedObservation, TypedObservation, TypedObservationSet,
};
pub use outcome::{ScenarioOutcome, ScenarioOutcomeEvidence, ScenarioOutcomeEvidenceError};
pub use output::{EVIDENCE_ENV, EvidenceOutput};
pub use record::AutomatedEvidenceReport;
#[cfg(test)]
pub(crate) use record::ScenarioAuthorityRecord;
pub(crate) use record::{AutomatedRunFailure, AutomatedScenarioEvidenceRecord};
pub use skip::{ScenarioSkip, ScenarioSkipConstructionError};

#[cfg(test)]
pub(crate) fn test_run_provenance(
    catalog_digest: acacia_validation::EvidenceDigest,
) -> acacia_validation::RunProvenance {
    acacia_validation::RunProvenance::new(acacia_validation::RunProvenanceInput {
        repository: acacia_validation::RepositoryState::new(
            acacia_validation::GitCommit::parse("1111111111111111111111111111111111111111")
                .unwrap(),
            false,
        ),
        catalog_digest,
        host_triple: "test-host".to_owned(),
        tool_versions: vec![
            acacia_validation::ToolVersion::new("acacia-acceptance", "test").unwrap(),
        ],
        features: Vec::new(),
        seed: None,
        fixture_digests: vec![
            acacia_validation::NamedDigest::new(
                "fixture-inventory",
                acacia_validation::EvidenceDigest::from_bytes(b"test fixtures"),
            )
            .unwrap(),
        ],
        log_digests: vec![
            acacia_validation::NamedDigest::new(
                "acceptance-report",
                acacia_validation::EvidenceDigest::from_bytes(b"test report"),
            )
            .unwrap(),
        ],
    })
    .unwrap()
}

#[cfg(test)]
#[path = "tests/evidence/artifact_tests/mod.rs"]
mod artifact_tests;
#[cfg(test)]
#[path = "tests/evidence/envelope_tests/mod.rs"]
mod envelope_tests;
#[cfg(test)]
#[path = "tests/evidence/failure_tests/mod.rs"]
mod failure_tests;
#[cfg(test)]
#[path = "tests/evidence/manual_tests/mod.rs"]
mod manual_tests;
#[cfg(test)]
#[path = "tests/evidence/model_tests/mod.rs"]
mod model_tests;
#[cfg(test)]
#[path = "tests/evidence/negative_control_tests/mod.rs"]
mod negative_control_tests;
#[cfg(test)]
#[path = "tests/evidence/observation_relation_tests/mod.rs"]
mod observation_relation_tests;
#[cfg(test)]
#[path = "tests/evidence/observation_tests/mod.rs"]
mod observation_tests;
#[cfg(test)]
#[path = "tests/evidence/outcome_binding_tests/mod.rs"]
mod outcome_binding_tests;
#[cfg(test)]
#[path = "tests/evidence/outcome_terminal_tests/mod.rs"]
mod outcome_terminal_tests;
#[cfg(test)]
#[path = "tests/evidence/outcome_tests/mod.rs"]
mod outcome_tests;
#[cfg(test)]
#[path = "tests/evidence/outline_identity_tests/mod.rs"]
mod outline_identity_tests;
#[cfg(test)]
#[path = "tests/evidence/record_tests/mod.rs"]
mod record_tests;
#[cfg(test)]
#[path = "tests/evidence/retry_tests/mod.rs"]
mod retry_tests;
#[cfg(test)]
#[path = "tests/evidence/skip_tests/mod.rs"]
mod skip_tests;
#[cfg(test)]
#[path = "tests/evidence/mod.rs"]
mod tests;

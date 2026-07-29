mod accumulator;
mod artifact;
mod collector;
mod envelope;
mod failure;
mod format;
mod manual;
mod model;
mod observation;
mod output;
mod runtime_metadata;

#[cfg(test)]
use crate::{ExecutionPartition, ScenarioExecutionId, ScenarioMetadata, ScenarioTeardownReport};
#[cfg(test)]
use accumulator::EvidenceAccumulator;

pub use artifact::{
    ArtifactLogicalPath, ArtifactLogicalPathError, ArtifactMediaType, ArtifactMediaTypeError,
    ScenarioArtifact, ScenarioArtifactId, ScenarioArtifactIdError, ScenarioArtifactSet,
    ScenarioArtifactSetError,
};
pub use collector::{EvidenceAggregationError, ScenarioEvidenceCollector};
pub use envelope::{AutomatedEvidenceEnvelope, AutomatedRunSubject};
pub use failure::{
    HarnessContractCode, HarnessContractCodeError, ProcessFailureOutcomeView,
    ScenarioAdapterFailurePhase, ScenarioArtifactFailureKind, ScenarioFailure,
    ScenarioFailureCategory, ScenarioFailureConstructionError, ScenarioFailureView,
    ScenarioHookErrorKind, ScenarioHookPhase, ScenarioStepErrorKind, ScenarioStepKind,
    ScenarioStepPhase,
};
pub use format::{EvidenceReport, EvidenceSummary, ScenarioEvidence, FINAL_MARKER};
pub use manual::{ManualEvidenceSubmission, ManualJudgmentArtifact};
pub use model::{
    CapabilityDecision, CapabilityDecisionEvidence, CapabilityDecisionEvidenceError,
    ScenarioTeardownEvidence, ScenarioTeardownEvidenceError, ScenarioTeardownNotStarted,
    ScenarioTeardownNotStartedKind,
};
pub use observation::{
    AuthorityBindingError, ExpectedValueAuthority, ExpectedValueAuthorityKind, ObservationContract,
    ObservationContractError, ObservationEvaluationError, ObservationExpectation, ObservationId,
    ObservationIdError, ObservationRequirement, ObservationSetContract, ObservationSetError,
    ObservationUnit, ObservationValue, ObservationValueKind, ObservationVerdict,
    ObservedObservation, TypedObservation, TypedObservationSet,
};
pub use output::{EvidenceOutput, EVIDENCE_ENV};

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
        fixture_digests: vec![acacia_validation::NamedDigest::new(
            "fixture-inventory",
            acacia_validation::EvidenceDigest::from_bytes(b"test fixtures"),
        )
        .unwrap()],
        log_digests: vec![acacia_validation::NamedDigest::new(
            "acceptance-report",
            acacia_validation::EvidenceDigest::from_bytes(b"test report"),
        )
        .unwrap()],
    })
    .unwrap()
}

#[cfg(test)]
mod artifact_tests;
#[cfg(test)]
mod envelope_tests;
#[cfg(test)]
mod failure_tests;
#[cfg(test)]
mod manual_tests;
#[cfg(test)]
mod model_tests;
#[cfg(test)]
mod observation_relation_tests;
#[cfg(test)]
mod observation_tests;
#[cfg(test)]
mod outline_identity_tests;
#[cfg(test)]
mod retry_tests;
#[cfg(test)]
mod tests;

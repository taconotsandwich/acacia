use acacia_validation::{EvidenceDigest, MutationId, MutationOutcome, NegativeControlId, OracleId};

use super::super::control::{
    WireMutation, WireMutationOutcome, WireMutationSource, WireNegativeControl,
    WireNegativeControlAttempt,
};
use super::{
    QualificationArtifact, QualificationValidatedObservation, artifact, execution_id, observation,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum QualificationMutationSource {
    CodeUnderTest {
        digest: EvidenceDigest,
    },
    ControlStimulus {
        control_id: NegativeControlId,
        digest: EvidenceDigest,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationMutation {
    pub(crate) digest: EvidenceDigest,
    pub(crate) mutation_id: MutationId,
    pub(crate) source: QualificationMutationSource,
    pub(crate) oracle_input_digest: EvidenceDigest,
    pub(crate) outcome: MutationOutcome,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationNegativeControlAttempt {
    pub(crate) execution_id: crate::ScenarioExecutionId,
    pub(crate) authority_digest: EvidenceDigest,
    pub(crate) control_id: NegativeControlId,
    pub(crate) observations: Option<Vec<QualificationValidatedObservation>>,
    pub(crate) artifacts: Vec<QualificationArtifact>,
    pub(crate) attempt_digest: EvidenceDigest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationNegativeControl {
    pub(crate) control_id: NegativeControlId,
    pub(crate) mutation_id: MutationId,
    pub(crate) oracle_id: OracleId,
    pub(crate) observation_id: crate::ObservationId,
    pub(crate) mutation: QualificationMutation,
    pub(crate) attempt: QualificationNegativeControlAttempt,
}

pub(super) fn negative_control(
    value: &WireNegativeControl,
) -> Result<QualificationNegativeControl, String> {
    Ok(QualificationNegativeControl {
        control_id: value.control_id.clone(),
        mutation_id: value.mutation_id.clone(),
        oracle_id: value.oracle_id.clone(),
        observation_id: observation::observation_id(&value.observation_id)?,
        mutation: mutation(&value.mutation),
        attempt: attempt(&value.attempt)?,
    })
}

fn mutation(value: &WireMutation) -> QualificationMutation {
    QualificationMutation {
        digest: value.digest.clone(),
        mutation_id: value.mutation_id.clone(),
        source: source(&value.source),
        oracle_input_digest: value.oracle_input_digest.clone(),
        outcome: mutation_outcome(value.outcome),
    }
}

fn source(value: &WireMutationSource) -> QualificationMutationSource {
    match value {
        WireMutationSource::CodeUnderTest { digest } => {
            QualificationMutationSource::CodeUnderTest {
                digest: digest.clone(),
            }
        }
        WireMutationSource::ControlStimulus { control_id, digest } => {
            QualificationMutationSource::ControlStimulus {
                control_id: control_id.clone(),
                digest: digest.clone(),
            }
        }
    }
}

fn attempt(
    value: &WireNegativeControlAttempt,
) -> Result<QualificationNegativeControlAttempt, String> {
    Ok(QualificationNegativeControlAttempt {
        execution_id: execution_id(
            &value.execution.scenario_id,
            value.execution.case_id.as_deref(),
        )?,
        authority_digest: value.authority_digest.clone(),
        control_id: value.control_id.clone(),
        observations: value
            .observations
            .as_ref()
            .map(|observations| {
                observations
                    .iter()
                    .map(observation::validated)
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?,
        artifacts: value
            .artifacts
            .iter()
            .map(artifact)
            .collect::<Result<_, _>>()?,
        attempt_digest: value.attempt_digest.clone(),
    })
}

pub(super) const fn mutation_outcome(value: WireMutationOutcome) -> MutationOutcome {
    match value {
        WireMutationOutcome::Caught => MutationOutcome::Caught,
        WireMutationOutcome::Survived => MutationOutcome::Survived,
        WireMutationOutcome::Timeout => MutationOutcome::Timeout,
        WireMutationOutcome::Unviable => MutationOutcome::Unviable,
    }
}

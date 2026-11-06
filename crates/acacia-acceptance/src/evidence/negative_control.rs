use std::fmt;

use acacia_validation::{
    EvidenceDigest, MutationEvidence, MutationEvidenceError, MutationId, MutationOutcome,
    MutationSource, NegativeControlId, OracleId,
};

use crate::{ScenarioExecutionId, contract::ScenarioEvidenceAuthority};

use super::{
    ScenarioArtifactSet,
    observation::{
        ObservationContract, ObservationId, ObservationSetError, ObservationValue,
        ObservationVerdict, ObservedObservation, TypedObservation, TypedObservationSet,
    },
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NegativeControlAttemptEvidence {
    execution_id: ScenarioExecutionId,
    authority_digest: EvidenceDigest,
    control_id: NegativeControlId,
    observations: Option<TypedObservationSet>,
    artifacts: ScenarioArtifactSet,
    digest: EvidenceDigest,
}

impl NegativeControlAttemptEvidence {
    pub(crate) fn observed(
        authority: &ScenarioEvidenceAuthority,
        control_id: &NegativeControlId,
        observations: Vec<ObservedObservation>,
        artifacts: ScenarioArtifactSet,
    ) -> Result<Self, NegativeControlEvidenceError> {
        let policy = authority.policy();
        let binding = policy.negative_control_binding(control_id).ok_or_else(|| {
            NegativeControlEvidenceError::UnknownControl {
                control_id: control_id.clone(),
            }
        })?;
        let observations = policy
            .observation_contract()
            .finalize(observations, &artifacts)
            .map_err(NegativeControlEvidenceError::InvalidObservationSet)?;
        let digest = attempt_digest(
            authority,
            binding.negative_control().id.clone(),
            Some(&observations),
            &artifacts,
        );
        Ok(Self {
            execution_id: authority.execution_id().clone(),
            authority_digest: authority.digest().clone(),
            control_id: binding.negative_control().id.clone(),
            observations: Some(observations),
            artifacts,
            digest,
        })
    }

    pub(crate) fn without_observation(
        authority: &ScenarioEvidenceAuthority,
        control_id: &NegativeControlId,
        artifacts: ScenarioArtifactSet,
    ) -> Result<Self, NegativeControlEvidenceError> {
        let policy = authority.policy();
        let binding = policy.negative_control_binding(control_id).ok_or_else(|| {
            NegativeControlEvidenceError::UnknownControl {
                control_id: control_id.clone(),
            }
        })?;
        let digest = attempt_digest(
            authority,
            binding.negative_control().id.clone(),
            None,
            &artifacts,
        );
        Ok(Self {
            execution_id: authority.execution_id().clone(),
            authority_digest: authority.digest().clone(),
            control_id: binding.negative_control().id.clone(),
            observations: None,
            artifacts,
            digest,
        })
    }

    #[must_use]
    pub const fn control_id(&self) -> &NegativeControlId {
        &self.control_id
    }

    #[must_use]
    pub const fn execution_id(&self) -> &ScenarioExecutionId {
        &self.execution_id
    }

    #[must_use]
    pub const fn authority_digest(&self) -> &EvidenceDigest {
        &self.authority_digest
    }

    #[must_use]
    pub const fn observations(&self) -> Option<&TypedObservationSet> {
        self.observations.as_ref()
    }

    #[must_use]
    pub const fn artifacts(&self) -> &ScenarioArtifactSet {
        &self.artifacts
    }

    #[must_use]
    pub const fn digest(&self) -> &EvidenceDigest {
        &self.digest
    }

    pub(crate) fn matches_authority(
        &self,
        authority: &ScenarioEvidenceAuthority,
        control_id: &NegativeControlId,
    ) -> bool {
        self.execution_id == *authority.execution_id()
            && self.authority_digest == *authority.digest()
            && self.control_id == *control_id
            && self.digest
                == attempt_digest(
                    authority,
                    control_id.clone(),
                    self.observations.as_ref(),
                    &self.artifacts,
                )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NegativeControlEvidence {
    control_id: NegativeControlId,
    mutation_id: MutationId,
    oracle_id: OracleId,
    observation_id: ObservationId,
    mutation: MutationEvidence,
    attempt: NegativeControlAttemptEvidence,
}

impl NegativeControlEvidence {
    pub(crate) fn from_catalog_attempt(
        authority: &ScenarioEvidenceAuthority,
        control_id: &NegativeControlId,
        outcome: MutationOutcome,
        observations: Option<Vec<ObservedObservation>>,
        artifacts: ScenarioArtifactSet,
    ) -> Result<Self, NegativeControlEvidenceError> {
        let policy = authority.policy();
        let binding = policy.negative_control_binding(control_id).ok_or_else(|| {
            NegativeControlEvidenceError::UnknownControl {
                control_id: control_id.clone(),
            }
        })?;
        let mutation_id = binding.negative_control().mutation_id.clone();
        let source = policy.negative_control_source(control_id).ok_or_else(|| {
            NegativeControlEvidenceError::UnknownControl {
                control_id: control_id.clone(),
            }
        })?;
        let attempt = match observations {
            Some(observations) => NegativeControlAttemptEvidence::observed(
                authority,
                control_id,
                observations,
                artifacts,
            )?,
            None => NegativeControlAttemptEvidence::without_observation(
                authority, control_id, artifacts,
            )?,
        };
        let mutation =
            MutationEvidence::new(mutation_id, source, attempt.digest().clone(), outcome)
                .map_err(NegativeControlEvidenceError::InvalidMutationEvidence)?;
        Self::new(authority, control_id, mutation, attempt)
    }

    pub(crate) fn new(
        authority: &ScenarioEvidenceAuthority,
        control_id: &NegativeControlId,
        mutation: MutationEvidence,
        attempt: NegativeControlAttemptEvidence,
    ) -> Result<Self, NegativeControlEvidenceError> {
        let policy = authority.policy();
        let binding = policy.negative_control_binding(control_id).ok_or_else(|| {
            NegativeControlEvidenceError::UnknownControl {
                control_id: control_id.clone(),
            }
        })?;
        let catalog_control = binding.negative_control();
        let observation_id = binding.oracle_observation_id().clone();
        if mutation.mutation_id() != &catalog_control.mutation_id {
            return Err(NegativeControlEvidenceError::MutationIdMismatch {
                catalog: catalog_control.mutation_id.clone(),
                evidence: mutation.mutation_id().clone(),
            });
        }
        let MutationSource::ControlStimulus(stimulus) = mutation.source() else {
            return Err(NegativeControlEvidenceError::MutationSourceNotControlStimulus);
        };
        if stimulus.control_id() != &catalog_control.id {
            return Err(NegativeControlEvidenceError::ControlIdMismatch {
                catalog: catalog_control.id.clone(),
                evidence: stimulus.control_id().clone(),
            });
        }
        if attempt.control_id() != &catalog_control.id {
            return Err(NegativeControlEvidenceError::AttemptControlMismatch {
                catalog: catalog_control.id.clone(),
                evidence: attempt.control_id().clone(),
            });
        }
        if !attempt.matches_authority(authority, control_id) {
            return Err(NegativeControlEvidenceError::AttemptAuthorityMismatch);
        }
        mutation
            .validate_current_inputs(
                &policy
                    .negative_control_source(control_id)
                    .expect("the catalog binding was resolved above"),
                attempt.digest(),
            )
            .map_err(NegativeControlEvidenceError::InvalidMutationEvidence)?;
        let observation_contract = policy
            .observation_contract()
            .contract(&observation_id)
            .expect("catalog bindings retain exact oracle observation contracts");
        validate_observation(
            mutation.outcome(),
            &observation_id,
            observation_contract,
            attempt
                .observations()
                .and_then(|observations| observations.observation(&observation_id)),
        )?;
        Ok(Self {
            control_id: catalog_control.id.clone(),
            mutation_id: catalog_control.mutation_id.clone(),
            oracle_id: catalog_control.oracle_id.clone(),
            observation_id,
            mutation,
            attempt,
        })
    }

    #[must_use]
    pub const fn control_id(&self) -> &NegativeControlId {
        &self.control_id
    }

    #[must_use]
    pub const fn mutation_id(&self) -> &MutationId {
        &self.mutation_id
    }

    #[must_use]
    pub const fn oracle_id(&self) -> &OracleId {
        &self.oracle_id
    }

    #[must_use]
    pub const fn observation_id(&self) -> &ObservationId {
        &self.observation_id
    }

    #[must_use]
    pub const fn mutation(&self) -> &MutationEvidence {
        &self.mutation
    }

    #[must_use]
    pub const fn attempt(&self) -> &NegativeControlAttemptEvidence {
        &self.attempt
    }

    #[must_use]
    pub fn observation(&self) -> Option<&TypedObservation> {
        self.attempt
            .observations()
            .and_then(|observations| observations.observation(&self.observation_id))
    }
}

fn attempt_digest(
    authority: &ScenarioEvidenceAuthority,
    control_id: NegativeControlId,
    observations: Option<&TypedObservationSet>,
    artifacts: &ScenarioArtifactSet,
) -> EvidenceDigest {
    let mut encoded = Vec::new();
    push_text(&mut encoded, "acacia-negative-control-attempt");
    push_text(
        &mut encoded,
        authority.execution_id().scenario_id().as_str(),
    );
    push_text(
        &mut encoded,
        authority
            .execution_id()
            .case_id()
            .map_or("", |case_id| case_id.as_str()),
    );
    push_text(&mut encoded, authority.digest().as_str());
    push_text(&mut encoded, authority.policy().digest().as_str());
    push_text(&mut encoded, control_id.as_str());
    match observations {
        Some(observations) => {
            push_text(&mut encoded, "observed");
            push_count(&mut encoded, observations.observations().len());
            for observation in observations.observations() {
                push_text(&mut encoded, observation.id().as_str());
                push_text(&mut encoded, observation.contract().unit().as_str());
                push_observation_value(&mut encoded, observation.actual());
                push_text(
                    &mut encoded,
                    match observation.verdict() {
                        ObservationVerdict::Match => "match",
                        ObservationVerdict::Mismatch => "mismatch",
                    },
                );
            }
        }
        None => push_text(&mut encoded, "not-observed"),
    }
    push_count(&mut encoded, artifacts.artifacts().len());
    for artifact in artifacts.artifacts() {
        push_text(&mut encoded, artifact.id().as_str());
        push_text(&mut encoded, artifact.logical_path().as_str());
        push_text(&mut encoded, artifact.media_type().as_str());
        encoded.extend_from_slice(&artifact.byte_len().to_be_bytes());
        push_text(&mut encoded, artifact.digest().as_str());
    }
    EvidenceDigest::from_bytes(&encoded)
}

fn push_observation_value(encoded: &mut Vec<u8>, value: &ObservationValue) {
    push_text(encoded, value.kind().as_str());
    match value {
        ObservationValue::Bool(value) => push_text(encoded, if *value { "true" } else { "false" }),
        ObservationValue::I64(value) => push_text(encoded, &value.to_string()),
        ObservationValue::U64(value) | ObservationValue::F64Bits(value) => {
            push_text(encoded, &value.to_string());
        }
        ObservationValue::F32Bits(value) => push_text(encoded, &value.to_string()),
        ObservationValue::Text(value) => push_text(encoded, value),
        ObservationValue::EvidenceDigest(value) => push_text(encoded, value.as_str()),
    }
}

fn push_count(encoded: &mut Vec<u8>, count: usize) {
    encoded.extend_from_slice(&(count as u64).to_be_bytes());
}

fn push_text(encoded: &mut Vec<u8>, value: &str) {
    push_count(encoded, value.len());
    encoded.extend_from_slice(value.as_bytes());
}

fn validate_observation(
    outcome: MutationOutcome,
    bound_id: &ObservationId,
    bound_contract: &ObservationContract,
    observation: Option<&TypedObservation>,
) -> Result<(), NegativeControlEvidenceError> {
    let expected_verdict = match outcome {
        MutationOutcome::Caught => ObservationVerdict::Mismatch,
        MutationOutcome::Survived => ObservationVerdict::Match,
        MutationOutcome::Timeout | MutationOutcome::Unviable => {
            if let Some(observation) = observation {
                return Err(NegativeControlEvidenceError::ObservationForbidden {
                    outcome,
                    observation_id: observation.id().clone(),
                });
            }
            return Ok(());
        }
    };
    let Some(observation) = observation else {
        return Err(NegativeControlEvidenceError::ObservationRequired { outcome });
    };
    if observation.id() != bound_id {
        return Err(NegativeControlEvidenceError::ObservationIdMismatch {
            bound: bound_id.clone(),
            evidence: observation.id().clone(),
        });
    }
    if observation.contract() != bound_contract {
        return Err(NegativeControlEvidenceError::ObservationContractMismatch {
            observation_id: bound_id.clone(),
        });
    }
    if observation.verdict() != expected_verdict {
        return Err(NegativeControlEvidenceError::ObservationVerdictMismatch {
            outcome,
            expected: expected_verdict,
            evidence: observation.verdict(),
        });
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NegativeControlEvidenceError {
    UnknownControl {
        control_id: NegativeControlId,
    },
    InvalidObservationSet(ObservationSetError),
    InvalidMutationEvidence(MutationEvidenceError),
    MutationIdMismatch {
        catalog: MutationId,
        evidence: MutationId,
    },
    MutationSourceNotControlStimulus,
    ControlIdMismatch {
        catalog: NegativeControlId,
        evidence: NegativeControlId,
    },
    AttemptControlMismatch {
        catalog: NegativeControlId,
        evidence: NegativeControlId,
    },
    AttemptAuthorityMismatch,
    ObservationRequired {
        outcome: MutationOutcome,
    },
    ObservationForbidden {
        outcome: MutationOutcome,
        observation_id: ObservationId,
    },
    ObservationIdMismatch {
        bound: ObservationId,
        evidence: ObservationId,
    },
    ObservationContractMismatch {
        observation_id: ObservationId,
    },
    ObservationVerdictMismatch {
        outcome: MutationOutcome,
        expected: ObservationVerdict,
        evidence: ObservationVerdict,
    },
}

impl fmt::Display for NegativeControlEvidenceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownControl { control_id } => write!(
                formatter,
                "negative-control ID `{control_id}` is absent from the scenario evidence policy"
            ),
            Self::InvalidObservationSet(error) => {
                write!(
                    formatter,
                    "invalid negative-control observation set: {error}"
                )
            }
            Self::InvalidMutationEvidence(error) => {
                write!(
                    formatter,
                    "invalid negative-control mutation evidence: {error}"
                )
            }
            Self::MutationIdMismatch { catalog, evidence } => write!(
                formatter,
                "negative-control mutation ID `{evidence}` does not match catalog ID `{catalog}`"
            ),
            Self::MutationSourceNotControlStimulus => formatter.write_str(
                "negative-control evidence must use the catalogued control stimulus source",
            ),
            Self::ControlIdMismatch { catalog, evidence } => write!(
                formatter,
                "mutation stimulus control ID `{evidence}` does not match catalog ID `{catalog}`"
            ),
            Self::AttemptControlMismatch { catalog, evidence } => write!(
                formatter,
                "negative-control attempt `{evidence}` does not match catalog ID `{catalog}`"
            ),
            Self::AttemptAuthorityMismatch => formatter.write_str(
                "negative-control attempt does not match the sealed scenario evidence authority",
            ),
            Self::ObservationRequired { outcome } => write!(
                formatter,
                "negative-control outcome `{outcome}` requires a typed observation"
            ),
            Self::ObservationForbidden {
                outcome,
                observation_id,
            } => write!(
                formatter,
                "negative-control outcome `{outcome}` cannot carry observation `{observation_id}`"
            ),
            Self::ObservationIdMismatch { bound, evidence } => write!(
                formatter,
                "negative-control observation `{evidence}` does not match bound ID `{bound}`"
            ),
            Self::ObservationContractMismatch { observation_id } => write!(
                formatter,
                "negative-control observation `{observation_id}` does not match its exact \
                 catalogued oracle contract"
            ),
            Self::ObservationVerdictMismatch {
                outcome,
                expected,
                evidence,
            } => write!(
                formatter,
                "negative-control outcome `{outcome}` requires observation verdict \
                 `{expected:?}`, not `{evidence:?}`"
            ),
        }
    }
}

impl std::error::Error for NegativeControlEvidenceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidObservationSet(error) => Some(error),
            Self::InvalidMutationEvidence(error) => Some(error),
            Self::UnknownControl { .. }
            | Self::MutationIdMismatch { .. }
            | Self::MutationSourceNotControlStimulus
            | Self::ControlIdMismatch { .. }
            | Self::AttemptControlMismatch { .. }
            | Self::AttemptAuthorityMismatch
            | Self::ObservationRequired { .. }
            | Self::ObservationForbidden { .. }
            | Self::ObservationIdMismatch { .. }
            | Self::ObservationContractMismatch { .. }
            | Self::ObservationVerdictMismatch { .. } => None,
        }
    }
}
